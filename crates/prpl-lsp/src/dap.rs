//! Debug Adapter Protocol (DAP) stdio server for PRPL (`prpl dap`).
//!
//! Implements standard `Content-Length`-framed DAP JSON-RPC transport and a
//! stateful debug adapter backed by `prpl-syntax` and the `prpl-vm` reference VM.

use prpl_syntax::ast::{Item, Program, Stmt};
use prpl_vm::{
    Value as VmValue, VmConfig, VmFault, VmOutcome, run_program_with_globals, show_value,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

/// Captured execution state of a launched PRPL program.
#[derive(Debug)]
struct LaunchedProgram {
    path: String,
    basename: String,
    globals: BTreeMap<String, VmValue>,
    stdout: String,
    stderr: String,
    exit_code: i32,
    exit_message: Option<String>,
    fault: Option<VmFault>,
    covered_lines: Vec<usize>,
    current_idx: Option<usize>,
    finished: bool,
}

/// Stateful PRPL Debug Adapter Protocol server.
#[derive(Debug, Default)]
pub struct DapServer {
    next_seq: u64,
    breakpoints: BTreeMap<String, BTreeSet<usize>>,
    program: Option<LaunchedProgram>,
    should_exit: bool,
}

impl DapServer {
    /// Create a fresh DAP server instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return `true` after a `disconnect` or `terminate` request has been handled.
    pub const fn should_exit(&self) -> bool {
        self.should_exit
    }

    /// Handle one decoded DAP request message and return outgoing responses and events.
    pub fn handle_message(&mut self, msg: &Value) -> Vec<Value> {
        let req_seq = msg.get("seq").and_then(Value::as_u64).unwrap_or(0);
        let command = msg.get("command").and_then(Value::as_str).unwrap_or("");
        let args = msg.get("arguments").unwrap_or(&Value::Null);

        match command {
            "initialize" => self.on_initialize(req_seq),
            "launch" => self.on_launch(req_seq, args),
            "setBreakpoints" => self.on_set_breakpoints(req_seq, args),
            "setExceptionBreakpoints" => {
                vec![self.ok_response(req_seq, command, json!({ "breakpoints": [] }))]
            }
            "configurationDone" => self.on_configuration_done(req_seq),
            "threads" => self.on_threads(req_seq),
            "stackTrace" => self.on_stack_trace(req_seq),
            "scopes" => self.on_scopes(req_seq),
            "variables" => self.on_variables(req_seq, args),
            "evaluate" => self.on_evaluate(req_seq, args),
            "next" | "stepIn" => self.on_step(req_seq, command),
            "continue" | "stepOut" => self.on_continue(req_seq, command),
            "disconnect" | "terminate" => self.on_disconnect(req_seq, command),
            _ => vec![self.err_response(
                req_seq,
                command,
                &format!("unsupported DAP command: {command}"),
            )],
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.next_seq += 1;
        self.next_seq
    }

    fn ok_response(&mut self, request_seq: u64, command: &str, body: Value) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("seq".to_owned(), Value::from(self.next_seq()));
        map.insert("type".to_owned(), Value::String("response".to_owned()));
        map.insert("request_seq".to_owned(), Value::from(request_seq));
        map.insert("success".to_owned(), Value::Bool(true));
        map.insert("command".to_owned(), Value::String(command.to_owned()));
        map.insert("body".to_owned(), body);
        Value::Object(map)
    }

    fn err_response(&mut self, request_seq: u64, command: &str, message: &str) -> Value {
        json!({
            "seq": self.next_seq(),
            "type": "response",
            "request_seq": request_seq,
            "success": false,
            "command": command,
            "message": message,
        })
    }

    fn event(&mut self, name: &str, body: Value) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("seq".to_owned(), Value::from(self.next_seq()));
        map.insert("type".to_owned(), Value::String("event".to_owned()));
        map.insert("event".to_owned(), Value::String(name.to_owned()));
        map.insert("body".to_owned(), body);
        Value::Object(map)
    }

    fn on_initialize(&mut self, req_seq: u64) -> Vec<Value> {
        let caps = json!({
            "supportsConfigurationDoneRequest": true,
            "supportsEvaluateForHovers": true,
            "supportsFunctionBreakpoints": false,
            "supportsSingleThreadExecutionRequests": true,
        });
        vec![
            self.ok_response(req_seq, "initialize", caps),
            self.event("initialized", json!({})),
        ]
    }

    fn on_launch(&mut self, req_seq: u64, args: &Value) -> Vec<Value> {
        let Some(program_path) = args.get("program").and_then(Value::as_str) else {
            return vec![self.err_response(req_seq, "launch", "missing required 'program' path")];
        };
        let cli_args = extract_cli_args(args);
        let source = match std::fs::read_to_string(program_path) {
            Ok(s) => s,
            Err(err) => {
                return vec![self.err_response(
                    req_seq,
                    "launch",
                    &format!("failed to read '{program_path}': {err}"),
                )];
            }
        };

        let parsed = prpl_syntax::parse(&source, program_path);
        if let Some(diag) = parsed.diags.first() {
            return vec![self.err_response(
                req_seq,
                "launch",
                &format!("parse error at line {}: {}", diag.line, diag.message),
            )];
        }

        let path_buf = PathBuf::from(program_path);
        let base_dir = path_buf
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        let cfg = VmConfig {
            base_dir,
            source_file: Some(path_buf),
            cli_args,
            ..VmConfig::default()
        };

        let (outcome, globals) = run_program_with_globals(&parsed.program, &cfg);
        let basename = file_basename(program_path);
        let covered_lines = collect_covered_lines(&parsed.program, &outcome, &basename);

        self.program = Some(LaunchedProgram {
            path: program_path.to_owned(),
            basename,
            globals,
            stdout: outcome.stdout,
            stderr: outcome.stderr,
            exit_code: outcome.exit_code,
            exit_message: outcome.exit_message,
            fault: outcome.fault,
            covered_lines,
            current_idx: None,
            finished: false,
        });

        vec![self.ok_response(req_seq, "launch", json!({}))]
    }

    fn on_set_breakpoints(&mut self, req_seq: u64, args: &Value) -> Vec<Value> {
        let source_path = args
            .get("source")
            .and_then(|s| s.get("path").or_else(|| s.get("name")))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let requested_lines = extract_requested_lines(args);
        let mut line_set = BTreeSet::new();
        let mut verified = Vec::with_capacity(requested_lines.len());
        for line in requested_lines {
            line_set.insert(line);
            verified.push(json!({
                "verified": true,
                "line": line,
                "source": { "path": source_path },
            }));
        }
        self.breakpoints.insert(source_path, line_set);
        vec![self.ok_response(
            req_seq,
            "setBreakpoints",
            json!({ "breakpoints": verified }),
        )]
    }

    fn on_configuration_done(&mut self, req_seq: u64) -> Vec<Value> {
        let mut out = vec![self.ok_response(req_seq, "configurationDone", json!({}))];
        let Some((path, basename, covered_lines)) = self
            .program
            .as_ref()
            .map(|p| (p.path.clone(), p.basename.clone(), p.covered_lines.clone()))
        else {
            return out;
        };

        if covered_lines.is_empty() {
            out.extend(self.emit_finish_events());
            return out;
        }

        let active_bps = self.active_breakpoints_for(&path, &basename);
        let bp_idx = covered_lines
            .iter()
            .position(|line| active_bps.contains(line));
        let (stop_idx, reason) = match bp_idx {
            Some(idx) => (idx, "breakpoint"),
            None => (0, "entry"),
        };

        if let Some(prog) = self.program.as_mut() {
            prog.current_idx = Some(stop_idx);
        }
        out.push(self.event(
            "stopped",
            json!({
                "reason": reason,
                "threadId": 1,
                "allThreadsStopped": true,
            }),
        ));
        out
    }

    fn on_threads(&mut self, req_seq: u64) -> Vec<Value> {
        vec![self.ok_response(
            req_seq,
            "threads",
            json!({
                "threads": [{ "id": 1, "name": "main" }],
            }),
        )]
    }

    fn on_stack_trace(&mut self, req_seq: u64) -> Vec<Value> {
        let Some(prog) = self.program.as_ref() else {
            return vec![self.ok_response(
                req_seq,
                "stackTrace",
                json!({ "stackFrames": [], "totalFrames": 0 }),
            )];
        };
        let line = prog
            .current_idx
            .and_then(|idx| prog.covered_lines.get(idx).copied())
            .or_else(|| prog.covered_lines.first().copied())
            .unwrap_or(1);
        let frame = json!({
            "id": 1,
            "name": "main",
            "source": {
                "name": prog.basename,
                "path": prog.path,
            },
            "line": line,
            "column": 1,
        });
        vec![self.ok_response(
            req_seq,
            "stackTrace",
            json!({ "stackFrames": [frame], "totalFrames": 1 }),
        )]
    }

    fn on_scopes(&mut self, req_seq: u64) -> Vec<Value> {
        vec![self.ok_response(
            req_seq,
            "scopes",
            json!({
                "scopes": [{
                    "name": "Globals",
                    "variablesReference": 1,
                    "expensive": false,
                }],
            }),
        )]
    }

    fn on_variables(&mut self, req_seq: u64, args: &Value) -> Vec<Value> {
        let var_ref = args
            .get("variablesReference")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if var_ref != 1 {
            return vec![self.ok_response(req_seq, "variables", json!({ "variables": [] }))];
        }
        let vars: Vec<Value> = self
            .program
            .as_ref()
            .map(|p| {
                p.globals
                    .iter()
                    .map(|(name, val)| {
                        json!({
                            "name": name,
                            "value": show_value(val),
                            "type": val.debugger_type(),
                            "variablesReference": 0,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        vec![self.ok_response(req_seq, "variables", json!({ "variables": vars }))]
    }

    fn on_evaluate(&mut self, req_seq: u64, args: &Value) -> Vec<Value> {
        let expr = args
            .get("expression")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if expr.is_empty() {
            return vec![self.err_response(req_seq, "evaluate", "empty expression")];
        }
        let Some(globals) = self.program.as_ref().map(|p| &p.globals) else {
            return vec![self.err_response(req_seq, "evaluate", "no program launched")];
        };

        if let Some(val) = lookup_dotted_global(globals, expr) {
            return vec![self.ok_response(
                req_seq,
                "evaluate",
                json!({
                    "result": show_value(val),
                    "type": val.debugger_type(),
                    "variablesReference": 0,
                }),
            )];
        }

        if is_unresolved_ident(expr) {
            return vec![self.err_response(
                req_seq,
                "evaluate",
                &format!("unknown identifier '{expr}'"),
            )];
        }

        match evaluate_expr_with_globals(globals, expr) {
            Ok(val) => vec![self.ok_response(
                req_seq,
                "evaluate",
                json!({
                    "result": show_value(&val),
                    "type": val.debugger_type(),
                    "variablesReference": 0,
                }),
            )],
            Err(err) => vec![self.err_response(req_seq, "evaluate", &err)],
        }
    }

    fn on_step(&mut self, req_seq: u64, command: &str) -> Vec<Value> {
        let mut out = vec![self.ok_response(req_seq, command, json!({}))];
        let next_idx = self.program.as_ref().and_then(|prog| {
            let next = prog.current_idx.map_or(0, |idx| idx + 1);
            (next < prog.covered_lines.len()).then_some(next)
        });
        if let Some(idx) = next_idx {
            if let Some(prog) = self.program.as_mut() {
                prog.current_idx = Some(idx);
            }
            out.push(self.event(
                "stopped",
                json!({
                    "reason": "step",
                    "threadId": 1,
                    "allThreadsStopped": true,
                }),
            ));
        } else {
            out.extend(self.emit_finish_events());
        }
        out
    }

    fn on_continue(&mut self, req_seq: u64, command: &str) -> Vec<Value> {
        let body = if command == "continue" {
            json!({ "allThreadsContinued": true })
        } else {
            json!({})
        };
        let mut out = vec![self.ok_response(req_seq, command, body)];
        let next_bp_idx = self.next_covered_breakpoint_index();
        if let Some(idx) = next_bp_idx {
            if let Some(prog) = self.program.as_mut() {
                prog.current_idx = Some(idx);
            }
            out.push(self.event(
                "stopped",
                json!({
                    "reason": "breakpoint",
                    "threadId": 1,
                    "allThreadsStopped": true,
                }),
            ));
        } else {
            out.extend(self.emit_finish_events());
        }
        out
    }

    fn on_disconnect(&mut self, req_seq: u64, command: &str) -> Vec<Value> {
        let mut out = vec![self.ok_response(req_seq, command, json!({}))];
        if command == "terminate" && self.program.as_ref().is_some_and(|p| !p.finished) {
            if let Some(prog) = self.program.as_mut() {
                prog.finished = true;
            }
            out.push(self.event("terminated", json!({})));
        }
        self.should_exit = true;
        out
    }

    fn next_covered_breakpoint_index(&self) -> Option<usize> {
        let prog = self.program.as_ref()?;
        let start = prog.current_idx.map_or(0, |idx| idx + 1);
        let active_bps = self.active_breakpoints_for(&prog.path, &prog.basename);
        prog.covered_lines
            .iter()
            .enumerate()
            .skip(start)
            .find_map(|(idx, line)| active_bps.contains(line).then_some(idx))
    }

    fn active_breakpoints_for(&self, path: &str, basename: &str) -> BTreeSet<usize> {
        let mut merged = BTreeSet::new();
        for (bp_path, lines) in &self.breakpoints {
            if bp_path == path || (!basename.is_empty() && file_basename(bp_path) == basename) {
                merged.extend(lines.iter().copied());
            }
        }
        merged
    }

    fn emit_finish_events(&mut self) -> Vec<Value> {
        let Some(prog) = self.program.as_mut() else {
            return Vec::new();
        };
        if prog.finished {
            return Vec::new();
        }
        prog.finished = true;
        let stdout = prog.stdout.clone();
        let stderr = prog.stderr.clone();
        let fault = prog.fault.clone();
        let exit_message = prog.exit_message.clone();
        let exit_code = prog.exit_code;

        let mut events = Vec::new();
        if !stdout.is_empty() {
            events.push(self.event("output", json!({ "category": "stdout", "output": stdout })));
        }
        if !stderr.is_empty() {
            events.push(self.event("output", json!({ "category": "stderr", "output": stderr })));
        }
        if let Some(f) = fault {
            events.push(self.event(
                "output",
                json!({
                    "category": "stderr",
                    "output": format!("[{}] line {}: {}\n", f.code, f.line, f.message),
                }),
            ));
        }
        if let Some(msg) = exit_message {
            events.push(self.event(
                "output",
                json!({
                    "category": "console",
                    "output": format!("exit: {msg}\n"),
                }),
            ));
        }
        events.push(self.event("exited", json!({ "exitCode": exit_code })));
        events.push(self.event("terminated", json!({})));
        events
    }
}

/// Run the DAP server over any `Content-Length`-framed `BufRead` + `Write` stream.
pub fn serve_dap<R: BufRead, W: Write>(mut reader: R, mut writer: W) -> io::Result<()> {
    let mut server = DapServer::new();
    while let Some(msg) = read_dap_frame(&mut reader)? {
        for out in server.handle_message(&msg) {
            write_dap_frame(&mut writer, &out)?;
        }
        if server.should_exit() {
            break;
        }
    }
    Ok(())
}

/// Run the DAP server over process standard input and standard output (`prpl dap`).
pub fn run_dap_stdio_server() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    serve_dap(stdin.lock(), stdout.lock())
}

/// Maximum allowed `Content-Length` for a single DAP frame (64 MiB), matching LSP framing.
const MAX_DAP_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// Read one `Content-Length`-framed DAP JSON message from `reader`.
pub fn read_dap_frame<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_len: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, val)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("Content-Length")
        {
            let parsed = val
                .trim()
                .parse::<usize>()
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
            content_len = Some(parsed);
        }
    }
    let Some(len) = content_len else {
        return Ok(None);
    };
    if len > MAX_DAP_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            prpl_diag::error_text!(lsp_frame_too_large),
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let parsed = serde_json::from_slice(&buf)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    Ok(Some(parsed))
}

/// Write one `Content-Length`-framed DAP JSON message to `writer`.
pub fn write_dap_frame<W: Write>(writer: &mut W, payload: &Value) -> io::Result<()> {
    let body = serde_json::to_string(payload)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    write!(writer, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    writer.flush()
}

fn extract_cli_args(args: &Value) -> Vec<String> {
    args.get("args")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn extract_requested_lines(args: &Value) -> Vec<usize> {
    if let Some(bps) = args.get("breakpoints").and_then(Value::as_array) {
        return bps
            .iter()
            .filter_map(|bp| bp.get("line").and_then(Value::as_u64))
            .filter_map(|l| usize::try_from(l).ok())
            .filter(|&l| l > 0)
            .collect();
    }
    args.get("lines")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_u64)
                .filter_map(|l| usize::try_from(l).ok())
                .filter(|&l| l > 0)
                .collect()
        })
        .unwrap_or_default()
}

fn collect_covered_lines(program: &Program, outcome: &VmOutcome, basename: &str) -> Vec<usize> {
    let mut lines = BTreeSet::new();
    for (file, line) in &outcome.covered_lines {
        if (*line > 0) && (basename.is_empty() || file == basename) {
            lines.insert(*line);
        }
    }
    for item in &program.items {
        let stmt = match item {
            Item::Stmt(s) => Some(s),
            Item::Export { item: inner, .. } => match inner.as_ref() {
                Item::Stmt(s) => Some(s),
                _ => None,
            },
            _ => None,
        };
        if let Some(s) = stmt {
            let line = stmt_line(s);
            if line > 0 {
                lines.insert(line);
            }
        }
    }
    lines.into_iter().collect()
}

const fn stmt_line(stmt: &Stmt) -> usize {
    match stmt {
        Stmt::Let { line, .. }
        | Stmt::Assign { line, .. }
        | Stmt::If { line, .. }
        | Stmt::Return { line, .. }
        | Stmt::Yield { line, .. }
        | Stmt::Defer { line, .. }
        | Stmt::Exit { line, .. }
        | Stmt::Skip { line }
        | Stmt::Stop { line }
        | Stmt::Expr { line, .. } => *line,
    }
}

fn file_basename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
        .to_owned()
}

fn is_unresolved_ident(expr: &str) -> bool {
    if matches!(expr, "true" | "false" | "null") {
        return false;
    }
    let mut chars = expr.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn lookup_dotted_global<'a>(
    globals: &'a BTreeMap<String, VmValue>,
    expr: &str,
) -> Option<&'a VmValue> {
    if let Some(direct) = globals.get(expr) {
        return Some(direct);
    }
    let mut parts = expr.split('.');
    let root = parts.next()?;
    let mut current = globals.get(root)?;
    for field in parts {
        match current {
            VmValue::Record(map) => {
                current = map.get(field)?;
            }
            _ => return None,
        }
    }
    Some(current)
}

fn evaluate_expr_with_globals(
    globals: &BTreeMap<String, VmValue>,
    expr: &str,
) -> Result<VmValue, String> {
    let mut snippet = String::new();
    for (name, val) in globals {
        if let Some(lit) = value_to_prpl_literal(val) {
            snippet.push_str("let ");
            snippet.push_str(name);
            snippet.push_str(" = ");
            snippet.push_str(&lit);
            snippet.push('\n');
        }
    }
    snippet.push_str("let __dap_eval_result__ = ");
    snippet.push_str(expr);
    snippet.push('\n');

    let parsed = prpl_syntax::parse(&snippet, "<dap-eval>");
    if let Some(diag) = parsed.diags.first() {
        return Err(diag.message.clone());
    }
    let cfg = VmConfig {
        max_steps: 10_000,
        forbid_io: true,
        ..VmConfig::default()
    };
    let (outcome, out_globals) = run_program_with_globals(&parsed.program, &cfg);
    if let Some(fault) = outcome.fault {
        return Err(format!(
            prpl_diag::error_text!(error_with_context),
            fault.code, fault.message
        ));
    }
    out_globals
        .get("__dap_eval_result__")
        .cloned()
        .ok_or_else(|| format!(prpl_diag::error_text!(evaluation_failed), expr))
}

fn value_to_prpl_literal(val: &VmValue) -> Option<String> {
    match val {
        VmValue::Int(i) => Some(i.to_string()),
        VmValue::Float(f) if f.is_finite() => Some(show_value(val)),
        VmValue::Decimal(s) => Some(format!("{s}d")),
        VmValue::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
        VmValue::Text(s) => Some(format!("`{}`", escape_prpl_text(s))),
        VmValue::Null => Some("null".to_owned()),
        VmValue::List(items) => {
            let elems: Option<Vec<String>> = items.iter().map(value_to_prpl_literal).collect();
            elems.map(|v| format!("[{}]", v.join(", ")))
        }
        VmValue::Record(fields) => {
            let mut pairs = Vec::with_capacity(fields.len());
            for (k, v) in fields {
                pairs.push(format!("{k}: {}", value_to_prpl_literal(v)?));
            }
            Some(format!("{{ {} }}", pairs.join(", ")))
        }
        _ => None,
    }
}

fn escape_prpl_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '`' => out.push_str("\\`"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            other => out.push(other),
        }
    }
    out
}

#[test]
fn debugger_escapes_text_before_replaying_it_in_source() {
    assert_eq!(escape_prpl_text("a\n\t`{x}`\\"), "a\\n\\t\\`\\{x\\}\\`\\\\");
}

#[test]
fn debugger_replays_decimal_boolean_and_text_globals_without_interpolation() {
    let globals = BTreeMap::from([
        ("amount".to_owned(), VmValue::Decimal("1.25".into())),
        ("enabled".to_owned(), VmValue::Bool(true)),
        ("message".to_owned(), VmValue::Text("a`{amount}\n".into())),
    ]);
    let replay = |expr| evaluate_expr_with_globals(&globals, expr).unwrap();
    assert!(matches!(replay("amount + 1.25d"), VmValue::Decimal(s) if s == "2.50"));
    assert!(matches!(replay("enabled"), VmValue::Bool(true)));
    assert!(matches!(replay("message"), VmValue::Text(s) if s == "a`{amount}\n"));
    assert_eq!(
        value_to_prpl_literal(&VmValue::Bool(false)).as_deref(),
        Some("false")
    );
    assert_eq!(value_to_prpl_literal(&VmValue::Float(f64::NAN)), None);
}
