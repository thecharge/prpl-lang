//! Mutant-schemata PIR instrumentation (`PRPL_MUTANT_ID` single-compile switch)
//! and compiler-pass OpenTelemetry span tracing (`prpl build --otel`, `Task 6.4`, `B-OBS-1`).

use crate::{PirExpr, PirModule, PirStmt};
use prpl_syntax::ast::BinOp;
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// One mutant site registered for single-compile `PRPL_MUTANT_ID` switching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemataMutant {
    /// 1-based mutant ID (`0` = unmutated baseline).
    pub id: u32,
    /// Enclosing function name (`"__main"` for top-level).
    pub function: String,
    /// Original operator.
    pub original: String,
    /// Replacement operator selected when `PRPL_MUTANT_ID == id`.
    pub replacement: String,
}

/// Complete mutant-schemata instrumentation plan for a [`PirModule`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemataPlan {
    /// Registered mutants in deterministic traversal order.
    pub mutants: Vec<SchemataMutant>,
}

/// Inspect a [`PirModule`] and assign deterministic 1-based `PRPL_MUTANT_ID`
/// switch IDs for all mutable binary operators (`+`/`-`, `==`/`!=`, `<`/`<=`, `>`/`>=`).
pub fn instrument_mutant_schemata(module: &PirModule) -> SchemataPlan {
    let mut plan = SchemataPlan::default();
    let mut next_id = 1u32;
    for f in &module.functions {
        collect_stmts_mutants(&f.name, &f.body, &mut next_id, &mut plan.mutants);
    }
    collect_stmts_mutants(
        "__main",
        &module.main_stmts,
        &mut next_id,
        &mut plan.mutants,
    );
    plan
}

fn collect_stmts_mutants(
    fn_name: &str,
    stmts: &[PirStmt],
    next_id: &mut u32,
    out: &mut Vec<SchemataMutant>,
) {
    for s in stmts {
        match s {
            PirStmt::Let { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Assert { cond: value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Defer(value)
            | PirStmt::Yield(value) => collect_expr_mutants(fn_name, value, next_id, out),
            PirStmt::Return(Some(e)) => collect_expr_mutants(fn_name, e, next_id, out),
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                collect_expr_mutants(fn_name, cond, next_id, out);
                collect_stmts_mutants(fn_name, then_body, next_id, out);
                collect_stmts_mutants(fn_name, else_body, next_id, out);
            }
            PirStmt::ForRange {
                start, end, body, ..
            } => {
                collect_expr_mutants(fn_name, start, next_id, out);
                collect_expr_mutants(fn_name, end, next_id, out);
                collect_stmts_mutants(fn_name, body, next_id, out);
            }
            PirStmt::While { cond, body } => {
                collect_expr_mutants(fn_name, cond, next_id, out);
                collect_stmts_mutants(fn_name, body, next_id, out);
            }
            PirStmt::ForRecordList { body, .. }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::MemLimit { body, .. }
            | PirStmt::Forever { body } => collect_stmts_mutants(fn_name, body, next_id, out),
            PirStmt::LetPattern { value, .. } | PirStmt::AssignTarget { value, .. } => {
                collect_expr_mutants(fn_name, value, next_id, out);
            }
            PirStmt::LoadCsv { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Return(None)
            | PirStmt::Print(_)
            | PirStmt::Exit(_) => {}
        }
    }
}

fn collect_expr_mutants(
    fn_name: &str,
    expr: &PirExpr,
    next_id: &mut u32,
    out: &mut Vec<SchemataMutant>,
) {
    match expr {
        PirExpr::Binary {
            op, left, right, ..
        } => {
            if let Some((orig, repl)) = mutant_binop_pair(*op) {
                out.push(SchemataMutant {
                    id: *next_id,
                    function: fn_name.to_owned(),
                    original: orig.to_owned(),
                    replacement: repl.to_owned(),
                });
                *next_id += 1;
            }
            collect_expr_mutants(fn_name, left, next_id, out);
            collect_expr_mutants(fn_name, right, next_id, out);
        }
        PirExpr::Unary { expr, .. } => collect_expr_mutants(fn_name, expr, next_id, out),
        PirExpr::Call { args, .. } => {
            for a in args {
                collect_expr_mutants(fn_name, a, next_id, out);
            }
        }
        PirExpr::Index { base, index, .. } => {
            collect_expr_mutants(fn_name, base, next_id, out);
            collect_expr_mutants(fn_name, index, next_id, out);
        }
        PirExpr::OrElse { left, fallback, .. } => {
            collect_expr_mutants(fn_name, left, next_id, out);
            collect_expr_mutants(fn_name, fallback, next_id, out);
        }
        PirExpr::Int(_)
        | PirExpr::Word { .. }
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Format(_)
        | PirExpr::Var(_, _)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Slice { .. }
        | PirExpr::As { .. }
        | PirExpr::Quantity { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Is { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_)
        | PirExpr::ForExpr(_, _) => {}
    }
}

/// Return the canonical mutant replacement operator for `op`.
pub const fn mutant_binop_pair(op: BinOp) -> Option<(&'static str, &'static str)> {
    match op {
        BinOp::Add => Some(("+", "-")),
        BinOp::Sub => Some(("-", "+")),
        BinOp::Mul => Some(("*", "/")),
        BinOp::Eq => Some(("==", "!=")),
        BinOp::Ne => Some(("!=", "==")),
        BinOp::Lt => Some(("<", "<=")),
        BinOp::Le => Some(("<=", "<")),
        BinOp::Gt => Some((">", ">=")),
        BinOp::Ge => Some((">=", ">")),
        _ => None,
    }
}

/// Compiler-pass OpenTelemetry span (`prpl build --otel`, `B-OBS-1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtelSpan {
    /// Pass name (e.g. `"prpl.parse"`, `"prpl.check"`, `"prpl.pir.lower"`, `"prpl.emit.c11"`).
    pub name: String,
    /// Duration in microseconds.
    pub duration_us: u64,
    /// UTC completion time in nanoseconds since the Unix epoch.
    #[serde(default)]
    pub end_time_unix_nano: u64,
    /// Status (`"OK"` or `"ERROR"`).
    pub status: String,
}

/// Lightweight OpenTelemetry pass tracer (`B-OBS-1`).
#[derive(Debug, Default)]
pub struct PassTracer {
    spans: Vec<OtelSpan>,
}

impl PassTracer {
    /// Measure and record one compiler pass span.
    pub fn trace<T>(&mut self, name: &str, f: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let out = f();
        let duration_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.record(name, duration_us, true);
        out
    }

    /// Record a span with explicit status.
    pub fn record(&mut self, name: &str, duration_us: u64, ok: bool) {
        let elapsed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        self.spans.push(OtelSpan {
            name: name.to_owned(),
            duration_us,
            end_time_unix_nano: u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX),
            status: if ok { "OK" } else { "ERROR" }.to_owned(),
        });
    }

    /// Recorded spans in execution order.
    pub fn spans(&self) -> &[OtelSpan] {
        &self.spans
    }

    /// Identity shared by the compiler's JSON lines and its OTLP representation.
    pub fn trace_id(&self) -> String {
        let first = self.spans.first().map_or(0, |span| span.end_time_unix_nano);
        format!("{first:016x}{:016x}", std::process::id())
    }

    /// Export spans in OTLP-compatible JSON structure (`resourceSpans`).
    pub fn to_otlp_json(&self) -> String {
        let trace_id = self.trace_id();
        let spans: Vec<_> = self
            .spans
            .iter()
            .enumerate()
            .map(|(index, span)| {
                let end = span.end_time_unix_nano;
                let start = end.saturating_sub(span.duration_us.saturating_mul(1000));
                serde_json::json!({
                    "traceId": trace_id, "spanId": format!("{:016x}", index + 1),
                    "name": format!("build.{}", span.name),
                    "startTimeUnixNano": start.to_string(), "endTimeUnixNano": end.to_string(),
                    "status": {"code": if span.status == "OK" {1} else {2}}
                })
            })
            .collect();
        let payload = serde_json::json!({
            "resourceSpans": [{
                "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "prpl-compiler" } }] },
                "scopeSpans": [{
                    "scope": { "name": "prpl-pir" },
                    "spans": spans,
                }]
            }]
        });
        serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned())
    }
}
