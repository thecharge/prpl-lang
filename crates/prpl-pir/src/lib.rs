//! Typed PRPL Intermediate Representation (PIR), arena-allocated SSA IR,
//! streaming `as` validator lowering, mutant-schemata instrumentation,
//! OpenTelemetry pass tracing, and mandatory structural verifier (`Tasks 6.1–6.4`).

pub mod lower;
pub mod schemata;
pub mod ssa;
pub mod validator;

pub use lower::lower_program;
pub use schemata::{
    OtelSpan, PassTracer, SchemataMutant, SchemataPlan, instrument_mutant_schemata,
    mutant_binop_pair,
};
pub use ssa::{
    BlockId, BoundsFact, RecordLayoutMeta, RegionId, SsaArena, SsaBlock, SsaFn, SsaInst, SsaModule,
    SsaTerminator, SsaValue, TaintTag, ValueId, lower_to_ssa, render_ssa_module, verify_ssa_module,
};
pub use validator::{
    FieldCheckOp, StreamFormat, StreamValidateStats, StreamValidationError, StreamValidatorPlan,
    count_required_fields, lower_stream_validator, validate_csv_streaming_zero_alloc,
};

use prpl_check::{RecordSchema, Ty, WaitKind};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Embedded `std/meta` build metadata emitted into native C11 binaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PirBuildMeta {
    /// Package version string.
    pub version: String,
    /// Git commit revision string.
    pub git_rev: String,
    /// Canonical `prpl.lock` SHA-256 hex digest.
    pub lock_sha256: String,
}

impl Default for PirBuildMeta {
    fn default() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            git_rev: "dev".to_owned(),
            lock_sha256: "0000000000000000000000000000000000000000000000000000000000000000"
                .to_owned(),
        }
    }
}

/// Foreign C function declaration (`extern fn`).
#[derive(Debug, Clone)]
pub struct PirExternFn {
    /// C symbol name.
    pub name: String,
    /// Parameters `(name, type)`.
    pub params: Vec<(String, Ty)>,
    /// Return type.
    pub ret: Ty,
}

/// Lowered `prove "name" { ... }` block ready for SMT lowering (`Task 7.2`).
#[derive(Debug, Clone)]
pub struct PirProve {
    /// Proof block name.
    pub name: String,
    /// Optional `@bound(n)` loop unroll bound.
    pub bound: Option<usize>,
    /// Body statements inside the proof block.
    pub body: Vec<PirStmt>,
}

/// Runtime validation metadata for declared `type` aliases, limits, and `check(...)` predicates.
#[derive(Debug, Clone)]
pub struct PirTypeCheck {
    /// Base type (`"int"`, `"float"`, `"text"`, `"bool"`, `"record"`, or named alias).
    pub base: String,
    /// Ordered alternatives of a union declaration for runtime schema validation.
    pub alternatives: Vec<String>,
    /// Generic value parameter names (e.g. `["currency"]` in `Money<currency: text>`).
    pub type_params: Vec<String>,
    /// Optional numeric/length bounds `(lo, hi, custom_message)`.
    pub limits: Option<(Option<f64>, Option<f64>, Option<String>)>,
    /// Record field validation rules (when `base == "record"`).
    pub fields: Vec<PirFieldCheck>,
    /// Optional `check(param => cond, "message")` predicate.
    pub check: Option<(String, Box<PirExpr>, String)>,
}

/// One record field's validation schema for `as T` runtime checks.
#[derive(Debug, Clone)]
pub struct PirFieldCheck {
    /// Field name.
    pub name: String,
    /// Field base type (`"int"`, `"float"`, `"text"`, `"bool"`, or named type).
    pub base: String,
    /// Optional `(lo, hi, custom_message)` limit bounds.
    pub limits: Option<(Option<f64>, Option<f64>, Option<String>)>,
}

/// A lowered, verified PIR module ready for any backend adapter.
#[derive(Debug, Clone)]
pub struct PirModule {
    /// Canonical record schemas (`BTreeMap` for reproducible builds).
    pub records: BTreeMap<String, RecordSchema>,
    /// Exact C11 scalar types for record fields (`(record, field) -> "uint8_t" | "uint32_t" | ...`).
    pub record_field_c_types: BTreeMap<(String, String), String>,
    /// Fixed-length array record fields (`(record, field) -> (elem_type_name, fixed_len)`).
    pub record_field_arrays: BTreeMap<(String, String), (String, usize)>,
    /// Runtime validation schemas for `type` declarations (`as T`, `check`, limits).
    pub type_checks: BTreeMap<String, PirTypeCheck>,
    /// Declared enums mapped to their ordered variant names.
    pub enums: BTreeMap<String, Vec<String>>,
    /// Records marked `@pack` (forbidding field reordering / padding).
    pub packed_records: BTreeSet<String>,
    /// Explicit `@align(N)` overrides keyed by record name.
    pub record_aligns: BTreeMap<String, usize>,
    /// Imported modules `(path, alias)` from `use` items (`std/*` or packages).
    pub imports: Vec<(String, String)>,
    /// Foreign `extern fn` declarations.
    pub externs: Vec<PirExternFn>,
    /// User-defined functions (overloads uniquely disambiguated).
    pub functions: Vec<PirFn>,
    /// Entry-file top-level statements (`main`).
    pub main_stmts: Vec<PirStmt>,
    /// Executable test blocks (`test "name" { ... }`).
    pub tests: Vec<PirTest>,
    /// Formal `prove` blocks (`prove "name" { ... }`).
    pub proves: Vec<PirProve>,
    /// Embedded `std/meta` metadata.
    pub build_meta: PirBuildMeta,
}

/// Lowered function in PIR.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct PirFn {
    /// Function name.
    pub name: String,
    /// Parameters `(name, type)`.
    pub params: Vec<(String, Ty)>,
    /// Optional default value expressions aligned with `params`.
    pub param_defaults: Vec<Option<PirExpr>>,
    /// True when the last parameter is a `...rest` variadic slice.
    pub has_rest_param: bool,
    /// Which parameters are declared `mut` (pass-by-reference writeback).
    pub mut_params: Vec<bool>,
    /// Return type.
    pub ret: Ty,
    /// Suspension coloring (`Sync` vs `MayWait`).
    pub wait_kind: WaitKind,
    /// True for generator functions (`: yield T`).
    pub is_generator: bool,
    /// True when marked `@isolate` (converts faults into `Fault` error values).
    pub is_isolated: bool,
    /// True when marked `@gpu` (pure compute kernel, `S-L3-5`).
    pub is_gpu: bool,
    /// True when marked `@checkpoint` (serializes state for `prpl resume`).
    pub is_checkpoint: bool,
    /// Optional `@stage("name")` cluster stage tag.
    pub stage_name: Option<String>,
    /// Optional `@span("name")` OpenTelemetry span tag.
    pub span_name: Option<String>,
    /// User-defined decorator names applied to this function (outer to inner).
    pub decorators: Vec<String>,
    /// True when marked `@decorator`.
    pub is_decorator: bool,
    /// Function body statements.
    pub body: Vec<PirStmt>,
}

/// Lowered test block in PIR.
#[derive(Debug, Clone)]
pub struct PirTest {
    /// Test display name.
    pub name: String,
    /// Optional `@doc("path")` path.
    pub doc_path: Option<String>,
    /// Leading `///` doc lines.
    pub doc: Vec<String>,
    /// Exact source span for doc recipe extraction.
    pub span: prpl_syntax::Span,
    /// Statements inside the test body.
    pub body: Vec<PirStmt>,
}

/// Right-hand action of a `T or E` / optional handler in PIR.
#[derive(Debug, Clone)]
pub enum PirOrAction {
    /// `or default_expr` (stored in `PirExpr::OrElse::fallback`).
    Default,
    /// `or return [expr]`
    Return(Option<Box<PirExpr>>),
    /// `or exit [expr]`
    Exit(Option<Box<PirExpr>>),
    /// `or skip`
    Skip,
    /// `or stop`
    Stop,
}

/// Target of an `x is ...` pattern/type test in PIR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PirIsTarget {
    /// `is null`
    Null,
    /// `is Type` or `is Enum.Variant(a, b)`
    Named {
        /// Path segments.
        path: Vec<String>,
        /// Extracted payload binding names.
        bindings: Vec<String>,
    },
}

/// Record literal entry in PIR.
#[derive(Debug, Clone)]
pub enum PirRecordField {
    /// `...expr`
    Spread(PirExpr),
    /// `name: value`
    Field {
        /// Field name.
        name: String,
        /// Field value expression.
        value: PirExpr,
    },
}

/// Index or slice item inside multi-axis `a[i, lo:hi]` in PIR.
#[derive(Debug, Clone)]
pub enum PirIndexItem {
    /// Single index `i`.
    Single(PirExpr),
    /// Slice `lo..hi`, `lo..=hi`, `lo:hi`, or stepped `lo..hi:step`.
    Slice {
        /// Optional start index.
        start: Option<Box<PirExpr>>,
        /// Optional end index.
        end: Option<Box<PirExpr>>,
        /// Optional step stride.
        step: Option<Box<PirExpr>>,
        /// True for inclusive `..=` slices.
        inclusive: bool,
    },
}

/// Structured destructuring pattern lowered into PIR (`Task 6.2`, `Task 13.2`).
#[derive(Debug, Clone)]
pub enum PirPattern {
    /// Identifier or `_`.
    Ident(String),
    /// List destructuring `[a, b = 1, ...rest]`.
    List(Vec<PirListPatItem>),
    /// Record destructuring `{ a, b: x = 1, ...rest }`.
    Record(Vec<PirRecPatField>),
}

/// One element in a PIR list destructuring pattern.
#[derive(Debug, Clone)]
pub enum PirListPatItem {
    /// `...rest`
    Rest(String),
    /// `pat [= default]`
    Item {
        /// Nested binding pattern.
        pat: PirPattern,
        /// Optional default value.
        default: Option<PirExpr>,
    },
}

/// One field in a PIR record destructuring pattern.
#[derive(Debug, Clone)]
pub enum PirRecPatField {
    /// `...rest`
    Rest(String),
    /// `field: pat [= default]`
    Field {
        /// Record field name.
        name: String,
        /// Nested binding pattern.
        pat: PirPattern,
        /// Optional default value.
        default: Option<PirExpr>,
    },
}

/// Lowered statement in PIR.
#[derive(Debug, Clone)]
pub enum PirStmt {
    /// Simple identifier variable declaration.
    Let {
        /// Variable name.
        name: String,
        /// Static type.
        ty: Ty,
        /// Initializer.
        value: PirExpr,
    },
    /// Destructuring or wildcard binding declaration (`let [a, b] = ...`, `let { x, y } = ...`, `let _ = ...`).
    LetPattern {
        /// Bound identifier names extracted from the pattern.
        names: Vec<String>,
        /// Full nested destructuring pattern for codegen.
        pattern: PirPattern,
        /// Static type of the right-hand value.
        ty: Ty,
        /// Initializer expression.
        value: PirExpr,
    },
    /// CSV file load + validation into a list of typed records (`read(path) as T[] or exit "msg"`).
    LoadCsv {
        /// Target list variable name.
        var_name: String,
        /// Record schema name.
        record_name: String,
        /// CSV file path expression.
        path: String,
        /// Message printed to stderr on failure (`exit 1`).
        exit_msg: String,
    },
    /// Simple variable assignment.
    Assign {
        /// Target variable name.
        name: String,
        /// Assignment operator.
        op: AssignOp,
        /// Right-hand value.
        value: PirExpr,
    },
    /// Indexed or field assignment (`arr[i] = v`, `obj.field = v`).
    AssignTarget {
        /// Target lvalue expression.
        target: PirExpr,
        /// Assignment operator.
        op: AssignOp,
        /// Right-hand value.
        value: PirExpr,
    },
    /// Conditional branch.
    If {
        /// Boolean condition.
        cond: PirExpr,
        /// Then body.
        then_body: Vec<PirStmt>,
        /// Optional else body.
        else_body: Vec<PirStmt>,
    },
    /// Counted integer range loop `for var in start..end`.
    ForRange {
        /// Loop variable.
        var: String,
        /// Inclusive start.
        start: PirExpr,
        /// Exclusive end.
        end: PirExpr,
        /// Body statements.
        body: Vec<PirStmt>,
    },
    /// Iteration over a record list variable `for var in list_var`.
    ForRecordList {
        /// Loop element variable.
        var: String,
        /// Record schema name.
        record_name: String,
        /// Source list variable name.
        list_var: String,
        /// Body statements.
        body: Vec<PirStmt>,
    },
    /// General iterable loop (`for pat in expr [cap N|auto]`).
    ForEach {
        /// Bound pattern variable names.
        pat_names: Vec<String>,
        /// Iterable expression.
        iter: PirExpr,
        /// Optional concurrency cap (`Some(0)` = `cap auto`, `Some(n)` = `cap n`).
        cap: Option<usize>,
        /// Body statements.
        body: Vec<PirStmt>,
    },
    /// Conditional loop `for cond { ... }`.
    While {
        /// Loop condition.
        cond: PirExpr,
        /// Body statements.
        body: Vec<PirStmt>,
    },
    /// Infinite loop `for { ... }`.
    Forever {
        /// Body statements.
        body: Vec<PirStmt>,
    },
    /// Structured concurrency range loop `for var in start..end cap N { ... }`.
    CapFor {
        /// Loop variable.
        var: String,
        /// Inclusive start.
        start: PirExpr,
        /// Exclusive end.
        end: PirExpr,
        /// Concurrency cap (`0` = auto).
        cap: usize,
        /// Body statements.
        body: Vec<PirStmt>,
    },
    /// Loop `skip` (`continue`).
    Skip,
    /// Loop `stop` (`break`).
    Stop,
    /// LIFO `defer expr` cleanup registration (`S-CTL-10`).
    Defer(PirExpr),
    /// Generator or `cap` loop `yield expr`.
    Yield(PirExpr),
    /// Bounded memory region `mem.limit(bytes, ...)`.
    MemLimit {
        /// Region memory cap in bytes.
        limit_bytes: u64,
        /// Region body statements.
        body: Vec<PirStmt>,
    },
    /// Return statement.
    Return(Option<PirExpr>),
    /// Print interpolated text segments followed by newline.
    Print(Vec<PirPrintPart>),
    /// Runtime assertion trapping `F001`.
    Assert {
        /// Condition expression.
        cond: PirExpr,
        /// Failure message.
        message: String,
        /// Source line.
        line: usize,
    },
    /// Exit program (`exit` or `exit "msg"`).
    Exit(Option<String>),
    /// Standalone expression statement.
    Expr(PirExpr),
}

/// Piece of a `print(...)` call or interpolated string.
#[derive(Debug, Clone)]
pub enum PirPrintPart {
    /// Constant literal text.
    Lit(String),
    /// Typed runtime expression.
    Expr(PirExpr, Ty),
}

/// Lowered typed expression in PIR (covers 100% of Level 1–3 AST expressions).
#[derive(Debug, Clone)]
pub enum PirExpr {
    /// 64-bit integer literal (physical unit erased).
    Int(i64),
    /// 64-bit float literal (physical unit erased).
    Float(f64),
    /// Boolean literal.
    Bool(bool),
    /// `null` literal.
    Null,
    /// Constant text literal.
    Text(String),
    /// Interpolated string expression (`"hello {name}"`).
    Format(Vec<PirPrintPart>),
    /// Variable reference.
    Var(String, Ty),
    /// List literal `[a, ...rest, b]`.
    List {
        /// Elements with spread flag `(is_spread, expr)`.
        items: Vec<(bool, PirExpr)>,
        /// Inferred element type.
        elem_ty: Ty,
    },
    /// Record literal `{ ...base, k: v }`.
    RecordLit {
        /// Record field initializers.
        fields: Vec<PirRecordField>,
        /// Result type.
        ty: Ty,
    },
    /// Integer range `start..end` (half-open) or `start..=end` (inclusive).
    Range {
        /// Inclusive start.
        start: Box<PirExpr>,
        /// End bound.
        end: Box<PirExpr>,
        /// True for `start..=end`.
        inclusive: bool,
    },
    /// Field access on a known record variable.
    Field {
        /// Base variable name.
        base: String,
        /// Record type name.
        record_name: String,
        /// Field name.
        field: String,
        /// Field type.
        ty: Ty,
    },
    /// General field / enum variant / module member access (`expr.field`).
    FieldExpr {
        /// Base expression.
        base: Box<PirExpr>,
        /// Field or member name.
        field: String,
        /// Inferred result type.
        ty: Ty,
    },
    /// List length `len(list_var)`.
    ListLen(String),
    /// Unary operation.
    Unary {
        /// Operator.
        op: UnaryOp,
        /// Operand.
        expr: Box<PirExpr>,
    },
    /// Binary operation.
    Binary {
        /// Operator.
        op: BinOp,
        /// Left operand.
        left: Box<PirExpr>,
        /// Right operand.
        right: Box<PirExpr>,
        /// Result type.
        ty: Ty,
    },
    /// Direct function call `callee(args...)`.
    Call {
        /// Function name.
        callee: String,
        /// Arguments.
        args: Vec<PirExpr>,
        /// Return type.
        ret_ty: Ty,
    },
    /// Module or value method call `receiver.method(args...)` (covers all `std/*` calls).
    MethodCall {
        /// Receiver expression (e.g. `math`, `json`, `board`, `xs`).
        receiver: Box<PirExpr>,
        /// Method or module function name.
        method: String,
        /// Arguments.
        args: Vec<PirExpr>,
        /// Return type.
        ret_ty: Ty,
    },
    /// Indirect call on a closure / higher-order expression `callee(args...)`.
    IndirectCall {
        /// Callable expression.
        callee: Box<PirExpr>,
        /// Arguments.
        args: Vec<PirExpr>,
        /// Return type.
        ret_ty: Ty,
    },
    /// Checked single-axis indexing `base[index]` (traps `F003` on out-of-bounds).
    Index {
        /// Base collection expression.
        base: Box<PirExpr>,
        /// Index expression.
        index: Box<PirExpr>,
        /// Element type.
        ty: Ty,
    },
    /// Slice or multi-axis indexing `base[lo:hi, ...]`.
    Slice {
        /// Base collection expression.
        base: Box<PirExpr>,
        /// Axis index/slice items.
        items: Vec<PirIndexItem>,
        /// Result type.
        ty: Ty,
    },
    /// Streaming validation cast `expr as T`.
    As {
        /// Input expression.
        expr: Box<PirExpr>,
        /// Target type.
        target_ty: Ty,
        /// Human-readable target type name.
        target_name: String,
        /// Generic value arguments (e.g. `["EUR"]` in `as Money<"EUR">`).
        type_args: Vec<String>,
        /// Optional inline limit bounds when casting to `int(lo, hi)` / `text(lo, hi)`.
        limits: Option<(Option<f64>, Option<f64>, Option<String>)>,
    },
    /// Physical unit literal (`9.81<m/s^2>`).
    Quantity {
        /// Numeric magnitude.
        value: f64,
        /// Unit expression string (e.g. `"m/s^2"`).
        unit: String,
    },
    /// Runtime range narrowing check (`let x: int(lo, hi) = expr`, traps `F005`).
    CheckRange {
        /// Inner expression.
        expr: Box<PirExpr>,
        /// Optional inclusive lower bound.
        lo: Option<f64>,
        /// Optional inclusive upper bound.
        hi: Option<f64>,
        /// 1-based source line.
        line: usize,
    },
    /// Pattern/type check `expr is Target`.
    Is {
        /// Tested expression.
        expr: Box<PirExpr>,
        /// Pattern target (`null` or `Type` / `Enum.Variant(a, b)`).
        target: PirIsTarget,
    },
    /// Error/optional handler `left or action`.
    OrElse {
        /// Fallible expression.
        left: Box<PirExpr>,
        /// Default fallback expression (for `PirOrAction::Default`, else `PirExpr::Null`).
        fallback: Box<PirExpr>,
        /// Exact `or` control-flow action.
        action: PirOrAction,
        /// Result type.
        ty: Ty,
    },
    /// Closure `(params) => body`.
    Lambda {
        /// Parameter list `(name, type)`.
        params: Vec<(String, Ty)>,
        /// Lowered body statements.
        body: Vec<PirStmt>,
        /// Return type.
        ret_ty: Ty,
    },
    /// Spread argument wrapper `...expr` inside calls.
    Spread(Box<PirExpr>),
    /// Loop expression `for ... { ... }`.
    ForExpr(Box<PirStmt>),
}

/// Structural PIR verifier ensuring record references, nested expressions/bodies,
/// and lowered SSA invariants hold across the entire module.
pub fn pir_verify(module: &PirModule) -> Result<(), String> {
    for stmt in &module.main_stmts {
        verify_stmt(stmt, &module.records)?;
    }
    for f in &module.functions {
        for stmt in &f.body {
            verify_stmt(stmt, &module.records)?;
        }
    }
    for t in &module.tests {
        for stmt in &t.body {
            verify_stmt(stmt, &module.records)?;
        }
    }
    for p in &module.proves {
        for stmt in &p.body {
            verify_stmt(stmt, &module.records)?;
        }
    }
    let ssa = lower_to_ssa(module);
    verify_ssa_module(&ssa)
}

fn verify_stmt(stmt: &PirStmt, records: &BTreeMap<String, RecordSchema>) -> Result<(), String> {
    match stmt {
        PirStmt::LoadCsv { record_name, .. } if !records.contains_key(record_name) => {
            Err(format!("PIR references unknown record '{record_name}'"))
        }
        PirStmt::ForRecordList {
            record_name, body, ..
        } => {
            if !records.contains_key(record_name) {
                return Err(format!("PIR references unknown record '{record_name}'"));
            }
            verify_stmts(body, records)
        }
        PirStmt::Let { value, .. }
        | PirStmt::LetPattern { value, .. }
        | PirStmt::Assign { value, .. }
        | PirStmt::Defer(value)
        | PirStmt::Yield(value)
        | PirStmt::Assert { cond: value, .. }
        | PirStmt::Expr(value) => verify_expr(value, records),
        PirStmt::AssignTarget { target, value, .. } => {
            verify_expr(target, records)?;
            verify_expr(value, records)
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            verify_expr(cond, records)?;
            verify_stmts(then_body, records)?;
            verify_stmts(else_body, records)
        }
        PirStmt::ForRange {
            start, end, body, ..
        }
        | PirStmt::CapFor {
            start, end, body, ..
        } => {
            verify_expr(start, records)?;
            verify_expr(end, records)?;
            verify_stmts(body, records)
        }
        PirStmt::ForEach { iter, body, .. } => {
            verify_expr(iter, records)?;
            verify_stmts(body, records)
        }
        PirStmt::While { cond, body } => {
            verify_expr(cond, records)?;
            verify_stmts(body, records)
        }
        PirStmt::Forever { body } | PirStmt::MemLimit { body, .. } => verify_stmts(body, records),
        PirStmt::Return(Some(e)) => verify_expr(e, records),
        PirStmt::Print(parts) => verify_parts(parts, records),
        PirStmt::LoadCsv { .. }
        | PirStmt::Return(None)
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Exit(_) => Ok(()),
    }
}

fn verify_stmts(stmts: &[PirStmt], records: &BTreeMap<String, RecordSchema>) -> Result<(), String> {
    for s in stmts {
        verify_stmt(s, records)?;
    }
    Ok(())
}

fn verify_parts(
    parts: &[PirPrintPart],
    records: &BTreeMap<String, RecordSchema>,
) -> Result<(), String> {
    for part in parts {
        if let PirPrintPart::Expr(e, _) = part {
            verify_expr(e, records)?;
        }
    }
    Ok(())
}

fn verify_expr(expr: &PirExpr, records: &BTreeMap<String, RecordSchema>) -> Result<(), String> {
    match expr {
        PirExpr::Field { record_name, .. } if !records.contains_key(record_name) => {
            Err(format!("PIR references unknown record '{record_name}'"))
        }
        PirExpr::Format(parts) => verify_parts(parts, records),
        PirExpr::List { items, .. } => items.iter().try_for_each(|(_, e)| verify_expr(e, records)),
        PirExpr::RecordLit { fields, .. } => fields.iter().try_for_each(|f| match f {
            PirRecordField::Spread(e) | PirRecordField::Field { value: e, .. } => {
                verify_expr(e, records)
            }
        }),
        PirExpr::Range { start, end, .. }
        | PirExpr::Binary {
            left: start,
            right: end,
            ..
        }
        | PirExpr::Index {
            base: start,
            index: end,
            ..
        } => {
            verify_expr(start, records)?;
            verify_expr(end, records)
        }
        PirExpr::Unary { expr: inner, .. }
        | PirExpr::FieldExpr { base: inner, .. }
        | PirExpr::As { expr: inner, .. }
        | PirExpr::Is { expr: inner, .. }
        | PirExpr::CheckRange { expr: inner, .. }
        | PirExpr::Spread(inner) => verify_expr(inner, records),
        PirExpr::Call { args, .. } => args.iter().try_for_each(|a| verify_expr(a, records)),
        PirExpr::MethodCall { receiver, args, .. } => {
            verify_expr(receiver, records)?;
            args.iter().try_for_each(|a| verify_expr(a, records))
        }
        PirExpr::IndirectCall { callee, args, .. } => {
            verify_expr(callee, records)?;
            args.iter().try_for_each(|a| verify_expr(a, records))
        }
        PirExpr::Slice { base, items, .. } => {
            verify_expr(base, records)?;
            verify_slice_items(items, records)
        }
        PirExpr::OrElse {
            left,
            fallback,
            action,
            ..
        } => {
            verify_expr(left, records)?;
            verify_expr(fallback, records)?;
            verify_or_action(action, records)
        }
        PirExpr::Lambda { body, .. } => verify_stmts(body, records),
        PirExpr::ForExpr(stmt) => verify_stmt(stmt, records),
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Quantity { .. }
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Var(_, _)
        | PirExpr::Field { .. }
        | PirExpr::ListLen(_) => Ok(()),
    }
}

fn verify_slice_items(
    items: &[PirIndexItem],
    records: &BTreeMap<String, RecordSchema>,
) -> Result<(), String> {
    for item in items {
        match item {
            PirIndexItem::Single(e) => verify_expr(e, records)?,
            PirIndexItem::Slice {
                start, end, step, ..
            } => {
                if let Some(s) = start {
                    verify_expr(s, records)?;
                }
                if let Some(e) = end {
                    verify_expr(e, records)?;
                }
                if let Some(st) = step {
                    verify_expr(st, records)?;
                }
            }
        }
    }
    Ok(())
}

fn verify_or_action(
    action: &PirOrAction,
    records: &BTreeMap<String, RecordSchema>,
) -> Result<(), String> {
    match action {
        PirOrAction::Return(Some(e)) | PirOrAction::Exit(Some(e)) => verify_expr(e, records),
        PirOrAction::Default
        | PirOrAction::Return(None)
        | PirOrAction::Exit(None)
        | PirOrAction::Skip
        | PirOrAction::Stop => Ok(()),
    }
}
