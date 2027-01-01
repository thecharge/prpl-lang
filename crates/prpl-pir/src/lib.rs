//! Typed PRPL Intermediate Representation (PIR), arena-allocated SSA IR,
//! streaming `as` validator lowering, mutant-schemata instrumentation,
//! OpenTelemetry pass tracing, and mandatory structural verifier (`Tasks 6.1–6.4`).

pub mod array;
pub mod array_view;
pub mod lower;
pub mod schemata;
pub mod ssa;
pub mod validator;
pub mod visit;

pub use lower::lower_program;

/// Internal PIR call name for non-coercing `check(...)` type contract guards.
pub const CHECK_TYPE_GUARD: &str = "__prpl_check_type";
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

use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_types::{RecordSchema, Ty, WaitKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Package selection for native modules with multiple allocation policies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PirMemory {
    /// Ordered package names and concrete engines. Index zero owns top-level code.
    pub packages: Vec<(String, String)>,
    /// Linked function to package index.
    pub functions: BTreeMap<String, usize>,
    /// Maximum application storage, when supplied by the deployment.
    pub budget: Option<u64>,
}

/// Embedded `std/meta` build metadata emitted into native C11 binaries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PirBuildMeta {
    /// Native allocation policy selected after linking.
    pub memory: Option<PirMemory>,
    /// True when the build enables native profiling, slot counters, or `OTel` emission.
    pub profile_otel: bool,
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
            memory: None,
            profile_otel: false,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            git_rev: "dev".to_owned(),
            lock_sha256: "0000000000000000000000000000000000000000000000000000000000000000"
                .to_owned(),
        }
    }
}

/// A numeric refinement endpoint with the precision of its source literal.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PirBound {
    /// An exact signed integer endpoint.
    Int(i64),
    /// An IEEE 754 binary64 endpoint.
    Float(f64),
}

/// Lower and upper numeric endpoints with an optional validation message.
pub type PirLimits = (Option<PirBound>, Option<PirBound>, Option<String>);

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
    /// One-based source location even for a proof with no statements.
    pub line: usize,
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
    /// Array axes checked before recursively converting the leaf values.
    pub axes: Vec<prpl_syntax::ast::ArrayDim>,
    /// Exact value when the declared type is a single literal.
    pub literal: Option<prpl_syntax::ast::LiteralType>,
    /// Select a union member from a common literal field before validation.
    pub discriminator: Option<prpl_syntax::record_contract::Discriminator>,
    /// An open dictionary keeps all validated fields.
    pub index: Option<std::sync::Arc<prpl_syntax::record_contract::RecordContract>>,
    /// Base type (`"int"`, `"float"`, `"text"`, `"bool"`, `"record"`, or named alias).
    pub base: String,
    /// Ordered alternatives of a union declaration for runtime schema validation.
    pub alternatives: Vec<String>,
    /// Generic value parameter names (e.g. `["currency"]` in `Money<currency: text>`).
    pub type_params: Vec<String>,
    /// Optional numeric/length bounds `(lo, hi, custom_message)`.
    pub limits: Option<PirLimits>,
    /// Record field validation rules (when `base == "record"`).
    pub fields: Vec<PirFieldCheck>,
    /// Optional `check(param => cond, "message")` predicate.
    pub check: Option<(String, Box<PirExpr>, String)>,
}

/// One record field's validation schema for `as T` runtime checks.
#[derive(Debug, Clone)]
pub struct PirFieldCheck {
    /// Omit a missing projected property but validate an explicit null.
    pub exact_optional: bool,
    /// Exact value for a directly declared literal field.
    pub literal: Option<prpl_syntax::ast::LiteralType>,
    /// Checked name, optionality and default value, even inside anonymous records.
    pub info: prpl_types::FieldInfo,
    /// Field base type or the key of a nested validation schema.
    pub base: String,
    /// Optional `(lo, hi, custom_message)` limit bounds.
    pub limits: Option<PirLimits>,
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

/// First-class optimization and formal-verification markers on a function (`46.1`).
///
/// Combines explicit user annotations (`@pure`, `@hot`, `@cold`, `@noalias`,
/// `@align(N)`, `@const_eval`, `@verify`) with compiler-inferred whole-program
/// facts so normal programs without decorators optimize automatically across
/// native, GPU, VM, WASM, container, and embedded targets.
#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct CompilerMarkers {
    /// `@pure` — explicit user purity contract.
    pub is_pure: bool,
    /// `@hot` — explicit user hot-path marker (`__attribute__((hot))`).
    pub is_hot: bool,
    /// `@cold` — explicit user cold-path marker (`__attribute__((cold))`).
    pub is_cold: bool,
    /// `@noalias` — disjoint memory guarantee marker.
    pub is_noalias: bool,
    /// `@align(N)` — explicit alignment in bytes (power of two).
    pub align_bytes: Option<u32>,
    /// `@const_eval` — evaluate at compile time for zero runtime cost.
    pub is_const_eval: bool,
    /// `@verify(pre, post)` — SMT proof obligations `(precondition, postcondition)`.
    pub verify_contracts: Vec<(PirExpr, PirExpr)>,
    /// Compiler-inferred purity across SCCs (zero decorators required).
    pub inferred_pure: bool,
    /// Compiler-inferred hot path (called inside loops).
    pub inferred_hot: bool,
    /// Compiler-inferred cold path (only reachable from error/exit branches).
    pub inferred_cold: bool,
    /// Per-parameter proven read-only non-escaping borrow flags (zero `pv_share`/`pv_clone`).
    pub readonly_params: Vec<bool>,
    /// Zero-PGO hot/cold call-graph cluster identifier (`Task 6.7`).
    /// `Some(id)` places the function in `.text.hot.c<id>`; `None` with cold markers uses `.text.cold`.
    pub cluster_id: Option<u32>,
    /// Bitmask of detected compiler idioms (loops, SIMD/packed ops, pure leaf, recursion, cold I/O).
    pub idiom_mask: u32,
}

impl CompilerMarkers {
    /// Function contains one or more loop constructs.
    pub const IDIOM_LOOP: u32 = 1 << 0;
    /// Function invokes packed/SIMD dot or matrix operations.
    pub const IDIOM_SIMD_PACKED: u32 = 1 << 1;
    /// Function is classified as cold / error-exit path.
    pub const IDIOM_IO_COLD: u32 = 1 << 2;
    /// Function is a pure leaf with zero callees.
    pub const IDIOM_PURE_LEAF: u32 = 1 << 3;
    /// Function participates in direct or mutual recursion (SCC size > 1 or self-call).
    pub const IDIOM_RECURSIVE: u32 = 1 << 4;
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
    /// Exclusive end in `body` of each parameter's validation and destructuring.
    /// A default can read any earlier binding, including a destructured field.
    pub param_setup_ends: Vec<usize>,
    /// True when the last parameter is a `...rest` variadic slice.
    pub has_rest_param: bool,
    /// Unit-bearing floats require a tagged quantity across the call boundary.
    pub has_quantity_signature: bool,
    /// Layouts retained across parameter binding and return.
    pub arrays: array::ArraySignature,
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
    /// First-class compiler optimization and verification markers.
    pub markers: CompilerMarkers,
    /// Function body statements.
    pub body: Vec<PirStmt>,
}

impl PirFn {
    /// Source statements after all parameter bindings and guards have run.
    pub fn statements(&self) -> &[PirStmt] {
        &self.body[self.param_setup_ends.last().copied().unwrap_or(0)..]
    }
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
        /// Declared input domain of a direct generated binding, before type erasure.
        input: Option<Box<lower::input::PirInput>>,
        /// Preserve rank and element layout independently of the list carrier.
        array: Option<Box<array::PirArray>>,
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
        /// Checked destination type. A scalar RHS can produce a heap-backed result.
        ty: Ty,
        /// Source line of the assignment operator.
        line: usize,
        /// Target variable name.
        name: String,
        /// Assignment operator.
        op: AssignOp,
        /// Right-hand value.
        value: PirExpr,
    },
    /// Indexed or field assignment (`arr[i] = v`, `obj.field = v`).
    AssignTarget {
        /// Constraints projected from the root of the assignment.
        guard: Option<prpl_syntax::range_guard::Guard>,
        /// Dictionary constraint retained from the target's lexical declaration.
        contract: Option<std::sync::Arc<prpl_syntax::record_contract::RecordContract>>,
        /// Original assignment line for runtime faults.
        line: usize,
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
        /// Last included value when inclusive, otherwise the first excluded value.
        end: PirExpr,
        /// Keep the source endpoint intact, even at `i64::MAX`.
        inclusive: bool,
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
        /// Last included value when inclusive, otherwise the first excluded value.
        end: PirExpr,
        /// Keep the source endpoint intact, even at `i64::MAX`.
        inclusive: bool,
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
        /// Failure message, evaluated after the condition, including interpolation.
        message: PirExpr,
        /// Source line.
        line: usize,
    },
    /// Exit program (`exit` or `exit "msg"`).
    Exit(Option<PirExpr>),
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

/// An operation whose meaning cannot be represented by signed 64-bit PIR.
/// Keep its input evaluation order and destination type through optimization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PirWord<T = Box<PirExpr>> {
    /// A prefixed literal whose positive magnitude exceeds the signed integer domain.
    Magnitude(u64),
    /// A wide integer literal (up to 512-bit unsigned magnitude) with optional unary negation.
    Wide([u64; 8], bool),
    /// Check the integer domain of a typed binding before publishing it.
    Bind(T),
    /// Fixed-width complement or checked negation.
    Unary(UnaryOp, T),
    /// Fixed-width masks, shifts, comparisons and checked arithmetic.
    Binary(BinOp, T, T),
}

impl<T> PirWord<T> {
    /// Visit each operand in evaluation order. A failure prevents later reads.
    pub fn try_for_each<E>(&self, mut visit: impl FnMut(&T) -> Result<(), E>) -> Result<(), E> {
        match self {
            Self::Magnitude(_) | Self::Wide(_, _) => Ok(()),
            Self::Bind(v) | Self::Unary(_, v) => visit(v),
            Self::Binary(_, left, right) => {
                visit(left)?;
                visit(right)
            }
        }
    }
}

/// Lowered typed expression in PIR (covers 100% of Level 1–3 AST expressions).
#[derive(Debug, Clone)]
pub enum PirExpr {
    /// 64-bit integer literal (physical unit erased).
    Int(i64),
    /// Preserve a sized integer operation instead of lowering it to signed int.
    Word {
        /// Width (including pointer-sized) and signedness of the operand.
        format: prpl_syntax::bitwise::IntFormat,
        /// Operands are evaluated once, from left to right.
        operation: PirWord,
        /// Diagnostic location of the operation.
        line: usize,
    },
    /// 64-bit float literal (physical unit erased).
    Float(f64),
    /// Exact base-10 decimal literal (`19.99d`, `10d`).
    Decimal(String),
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
    /// Validate the declared ranges before publishing a value.
    CheckContract {
        /// Value evaluated exactly once.
        expr: Box<PirExpr>,
        /// Recursive plan shared with the interpreter.
        guard: prpl_syntax::range_guard::Guard,
        /// A fallible function can return its error unchanged.
        fallible: bool,
        /// Source line of this store, argument or return.
        line: usize,
    },
    /// Validate surviving fields of a typed record after all its spreads.
    CheckRecord {
        /// Evaluate once before reading fields.
        expr: Box<PirExpr>,
        /// Bounds and diagnostic for each checked field.
        ranges: Vec<prpl_syntax::record_ranges::MergedRange>,
        /// Source binding line.
        line: usize,
    },
    /// Single-line ternary conditional `cond ? then_expr : else_expr`.
    Ternary {
        /// Boolean condition.
        cond: Box<PirExpr>,
        /// Value when `cond` is true.
        then_expr: Box<PirExpr>,
        /// Value when `cond` is false.
        else_expr: Box<PirExpr>,
        /// Result type.
        ty: Ty,
    },
    /// Integer range `start..end` (half-open) or `start..=end` (inclusive).
    Range {
        /// Source line of the operation.
        line: usize,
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
        /// Source line of the operation.
        line: usize,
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
        /// Source line of the operation.
        line: usize,
        /// Operator.
        op: UnaryOp,
        /// Operand.
        expr: Box<PirExpr>,
    },
    /// Binary operation.
    Binary {
        /// Operator source line.
        line: usize,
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
        /// Source line of the call.
        line: usize,
        /// Function name.
        callee: String,
        /// Arguments.
        args: Vec<PirExpr>,
        /// Return type.
        ret_ty: Ty,
    },
    /// Module or value method call `receiver.method(args...)` (covers all `std/*` calls).
    MethodCall {
        /// Source line of the field selection, retained for runtime faults.
        line: usize,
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
        /// Source line of the access.
        line: usize,
        /// Base collection expression.
        base: Box<PirExpr>,
        /// Index expression.
        index: Box<PirExpr>,
        /// Element type.
        ty: Ty,
    },
    /// Slice or multi-axis indexing `base[lo:hi, ...]`.
    Slice {
        /// Source line of the access.
        line: usize,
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
        limits: Option<PirLimits>,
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
        /// Expected scalar before measuring a numeric value or text length.
        scalar: prpl_syntax::range_guard::Scalar,
        /// Inner expression.
        expr: Box<PirExpr>,
        /// Optional inclusive lower bound.
        lo: Option<PirBound>,
        /// Optional inclusive upper bound.
        hi: Option<PirBound>,
        /// Optional diagnostic from the refinement declaration.
        message: Option<String>,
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
    ForExpr(Box<PirStmt>, usize),
}

impl PirExpr {
    /// True for expressions whose checked value is text. Backends must not
    /// interpret text operands as native pointer arithmetic or ordering.
    #[must_use]
    pub fn is_text(&self) -> bool {
        matches!(
            self,
            Self::Text(_)
                | Self::Format(_)
                | Self::Var(_, Ty::Text)
                | Self::Ternary { ty: Ty::Text, .. }
                | Self::Binary { ty: Ty::Text, .. }
                | Self::Field { ty: Ty::Text, .. }
                | Self::FieldExpr { ty: Ty::Text, .. }
                | Self::Index { ty: Ty::Text, .. }
                | Self::Slice { ty: Ty::Text, .. }
                | Self::OrElse { ty: Ty::Text, .. }
                | Self::Call {
                    ret_ty: Ty::Text,
                    ..
                }
                | Self::MethodCall {
                    ret_ty: Ty::Text,
                    ..
                }
                | Self::IndirectCall {
                    ret_ty: Ty::Text,
                    ..
                }
        )
    }
}

/// Structural PIR verifier ensuring record references, nested expressions/bodies,
/// and lowered SSA invariants hold across the entire module.
pub fn pir_verify(module: &PirModule) -> Result<(), String> {
    use visit::Visitor;
    let mut verifier = RecordVerifier(&module.records);
    verifier.block(&module.main_stmts)?;
    for function in &module.functions {
        verify_parameters(function)?;
        for expr in function.param_defaults.iter().flatten() {
            verifier.expr(expr)?;
        }
        verifier.block(&function.body)?;
    }
    for schema in module.type_checks.values() {
        if let Some((_, expr, _)) = &schema.check {
            verifier.expr(expr)?;
        }
    }
    for test in &module.tests {
        verifier.block(&test.body)?;
    }
    for proof in &module.proves {
        verifier.block(&proof.body)?;
    }
    verify_ssa_module(&lower_to_ssa(module))
}

fn verify_parameters(function: &PirFn) -> Result<(), String> {
    let ends = &function.param_setup_ends;
    if ends.len() != function.params.len()
        || function.param_defaults.len() != ends.len()
        || function.mut_params.len() != ends.len()
        || !ends.is_sorted()
        || ends.last().is_some_and(|end| *end > function.body.len())
    {
        return Err(format!(
            prpl_diag::error_text!(invalid_pir_parameters),
            function.name
        ));
    }
    Ok(())
}

struct RecordVerifier<'a>(&'a BTreeMap<String, RecordSchema>);

impl RecordVerifier<'_> {
    fn require_record(&self, name: &str) -> Result<(), String> {
        if self.0.contains_key(name) {
            Ok(())
        } else {
            Err(format!(prpl_diag::error_text!(missing_pir_record), name))
        }
    }
}

impl visit::Visitor for RecordVerifier<'_> {
    type Break = String;

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), String> {
        if let PirStmt::LoadCsv { record_name, .. } | PirStmt::ForRecordList { record_name, .. } =
            stmt
        {
            self.require_record(record_name)?;
        }
        visit::walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), String> {
        if let PirExpr::Field { record_name, .. } = expr {
            self.require_record(record_name)?;
        }
        visit::walk_expr(self, expr)
    }
}
