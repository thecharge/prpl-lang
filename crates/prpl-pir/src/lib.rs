//! Typed PRPL Intermediate Representation (PIR), arena-allocated SSA IR,
//! streaming `as` validator lowering, mutant-schemata instrumentation,
//! OpenTelemetry pass tracing, and mandatory structural verifier (`Tasks 6.1–6.4`).

pub mod schemata;
pub mod ssa;
pub mod validator;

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

use prpl_check::{CheckResult, RecordSchema, Ty, WaitKind};
use prpl_syntax::ast::{
    AssignOp, BinOp, Block, ElseBranch, Expr, ExternDecl, FnDecl, ForKind, IndexItem, Item,
    LambdaBody, OrAction, Pattern, Program, Stmt, StrPart, UnaryOp,
};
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
            version: "0.1.0".to_owned(),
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

/// A lowered, verified PIR module ready for any backend adapter.
#[derive(Debug, Clone)]
pub struct PirModule {
    /// Canonical record schemas (`BTreeMap` for reproducible builds).
    pub records: BTreeMap<String, RecordSchema>,
    /// Records marked `@pack` (forbidding field reordering / padding).
    pub packed_records: BTreeSet<String>,
    /// Explicit `@align(N)` overrides keyed by record name.
    pub record_aligns: BTreeMap<String, usize>,
    /// Foreign `extern fn` declarations.
    pub externs: Vec<PirExternFn>,
    /// User-defined functions.
    pub functions: Vec<PirFn>,
    /// Entry-file top-level statements (`main`).
    pub main_stmts: Vec<PirStmt>,
    /// Executable test blocks (`test "name" { ... }`).
    pub tests: Vec<PirTest>,
    /// Embedded `std/meta` metadata.
    pub build_meta: PirBuildMeta,
}

/// Lowered function in PIR.
#[derive(Debug, Clone)]
pub struct PirFn {
    /// Function name.
    pub name: String,
    /// Parameters `(name, type)`.
    pub params: Vec<(String, Ty)>,
    /// Return type.
    pub ret: Ty,
    /// Suspension coloring (`Sync` vs `MayWait`).
    pub wait_kind: WaitKind,
    /// True for generator functions (`: yield T`).
    pub is_generator: bool,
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

/// Lowered statement in PIR.
#[derive(Debug, Clone)]
pub enum PirStmt {
    /// Variable declaration.
    Let {
        /// Variable name.
        name: String,
        /// Static type.
        ty: Ty,
        /// Initializer.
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
    /// Assignment.
    Assign {
        /// Target variable name.
        name: String,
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
    /// Structured concurrency loop `for var in start..end cap N { ... }`.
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

/// Piece of a `print(...)` call.
#[derive(Debug, Clone)]
pub enum PirPrintPart {
    /// Constant literal text.
    Lit(String),
    /// Typed runtime expression.
    Expr(PirExpr, Ty),
}

/// Lowered typed expression in PIR.
#[derive(Debug, Clone)]
pub enum PirExpr {
    /// 64-bit integer literal.
    Int(i64),
    /// 64-bit float literal.
    Float(f64),
    /// Boolean literal.
    Bool(bool),
    /// Constant text literal.
    Text(String),
    /// Variable reference.
    Var(String, Ty),
    /// Field access on a record variable.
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
    /// Function call.
    Call {
        /// Function name.
        callee: String,
        /// Arguments.
        args: Vec<PirExpr>,
        /// Return type.
        ret_ty: Ty,
    },
    /// Checked indexing `base[index]` (traps `F003` on out-of-bounds).
    Index {
        /// Base collection expression.
        base: Box<PirExpr>,
        /// Index expression.
        index: Box<PirExpr>,
        /// Element type.
        ty: Ty,
    },
    /// Fallback propagation `left or fallback`.
    OrElse {
        /// Fallible expression.
        left: Box<PirExpr>,
        /// Default value expression.
        fallback: Box<PirExpr>,
        /// Result type.
        ty: Ty,
    },
}

/// Lower a checked AST `Program` into a typed `PirModule`.
pub fn lower_program(program: &Program, checked: &CheckResult) -> PirModule {
    let mut ctx = LowerCtx {
        checked,
        vars: BTreeMap::new(),
    };
    let mut functions = Vec::new();
    let mut externs = Vec::new();
    let mut main_stmts = Vec::new();
    let mut tests = Vec::new();
    let mut packed_records = BTreeSet::new();
    let mut record_aligns = BTreeMap::new();

    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::TypeDecl(td) => {
                for dec in &td.decorators {
                    if dec.name == "pack" {
                        packed_records.insert(td.name.clone());
                    } else if dec.name == "align"
                        && let Some(Expr::Int { value, .. }) = dec.args.first()
                        && let Ok(al) = usize::try_from(*value)
                    {
                        record_aligns.insert(td.name.clone(), al);
                    }
                }
            }
            Item::ExternDecl(ex) => externs.push(lower_extern(ex)),
            Item::FnDecl(fd) => functions.push(ctx.lower_fn(fd)),
            Item::TestDecl(td) => {
                let doc_path = td.decorators.iter().find_map(|d| {
                    if d.name == "doc" {
                        d.args.first().and_then(extract_plain_str)
                    } else {
                        None
                    }
                });
                let saved = ctx.vars.clone();
                let body = ctx.lower_block(&td.body);
                ctx.vars = saved;
                tests.push(PirTest {
                    name: td.name.clone(),
                    doc_path,
                    doc: td.doc.clone(),
                    span: td.span,
                    body,
                });
            }
            Item::Stmt(stmt) => {
                if let Some(ps) = ctx.lower_stmt(stmt) {
                    main_stmts.push(ps);
                }
            }
            _ => {}
        }
    }

    PirModule {
        records: checked.records.clone(),
        packed_records,
        record_aligns,
        externs,
        functions,
        main_stmts,
        tests,
        build_meta: PirBuildMeta::default(),
    }
}

fn lower_extern(ex: &ExternDecl) -> PirExternFn {
    let params = ex
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let name = match &p.pat {
                Pattern::Ident(n) => n.clone(),
                _ => format!("arg{i}"),
            };
            (name, type_expr_to_ty(&p.ty))
        })
        .collect();
    let ret = ex
        .ret
        .as_ref()
        .map_or(Ty::Void, |r| type_expr_to_ty(&r.ok_ty));
    PirExternFn {
        name: ex.name.clone(),
        params,
        ret,
    }
}

fn type_expr_to_ty(ty: &prpl_syntax::ast::TypeExpr) -> Ty {
    match ty {
        prpl_syntax::ast::TypeExpr::Named { path, .. } => match path.last().map(String::as_str) {
            Some("int") => Ty::Int,
            Some("float") => Ty::Float,
            Some("bool") => Ty::Bool,
            Some("text") => Ty::Text,
            Some(other) => Ty::Record(other.to_owned()),
            None => Ty::Unknown,
        },
        prpl_syntax::ast::TypeExpr::Limits { base, .. } => type_expr_to_ty(base),
        prpl_syntax::ast::TypeExpr::List(elem) => Ty::List(Box::new(type_expr_to_ty(elem))),
        _ => Ty::Unknown,
    }
}

/// Structural PIR verifier ensuring record references and lowered SSA invariants hold.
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
    let ssa = lower_to_ssa(module);
    verify_ssa_module(&ssa)
}

fn verify_stmt(stmt: &PirStmt, records: &BTreeMap<String, RecordSchema>) -> Result<(), String> {
    match stmt {
        PirStmt::LoadCsv { record_name, .. } | PirStmt::ForRecordList { record_name, .. }
            if !records.contains_key(record_name) =>
        {
            Err(format!("PIR references unknown record '{record_name}'"))
        }
        PirStmt::If {
            then_body,
            else_body,
            ..
        } => {
            for s in then_body.iter().chain(else_body.iter()) {
                verify_stmt(s, records)?;
            }
            Ok(())
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::CapFor { body, .. }
        | PirStmt::MemLimit { body, .. } => {
            for s in body {
                verify_stmt(s, records)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

struct LowerCtx<'a> {
    checked: &'a CheckResult,
    vars: BTreeMap<String, Ty>,
}

impl LowerCtx<'_> {
    fn lower_fn(&mut self, fd: &FnDecl) -> PirFn {
        let saved = self.vars.clone();
        let sig = self.checked.functions.get(&fd.name);
        let mut params = Vec::new();
        for (idx, p) in fd.params.iter().enumerate() {
            if let Pattern::Ident(name) = &p.pat {
                let ty = sig
                    .and_then(|s| s.params.get(idx))
                    .cloned()
                    .unwrap_or(Ty::Int);
                self.vars.insert(name.clone(), ty.clone());
                params.push((name.clone(), ty));
            }
        }
        let ret = sig.map_or(Ty::Void, |s| s.ret.clone());
        let is_generator = fd.ret.as_ref().is_some_and(|r| r.is_yield);
        let body = self.lower_block(&fd.body);
        let wait_kind = if is_generator || body_may_wait(&body) {
            WaitKind::MayWait
        } else {
            WaitKind::Sync
        };
        self.vars = saved;
        PirFn {
            name: fd.name.clone(),
            params,
            ret,
            wait_kind,
            is_generator,
            body,
        }
    }

    fn lower_block(&mut self, block: &Block) -> Vec<PirStmt> {
        let mut out = Vec::new();
        for stmt in &block.stmts {
            if let Some(ps) = self.lower_stmt(stmt) {
                out.push(ps);
            }
        }
        out
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> Option<PirStmt> {
        match stmt {
            Stmt::Let { pat, value, .. } => {
                let Pattern::Ident(name) = pat else {
                    return None;
                };
                if let Some(csv) = self.try_lower_csv_load(name, value) {
                    return Some(csv);
                }
                let (expr, ty) = self.lower_expr(value);
                self.vars.insert(name.clone(), ty.clone());
                Some(PirStmt::Let {
                    name: name.clone(),
                    ty,
                    value: expr,
                })
            }
            Stmt::Assign {
                target, op, value, ..
            } => {
                if let Expr::Ident { name, .. } = target {
                    let (val, _) = self.lower_expr(value);
                    Some(PirStmt::Assign {
                        name: name.clone(),
                        op: *op,
                        value: val,
                    })
                } else {
                    None
                }
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                let (cond_e, _) = self.lower_expr(cond);
                let then_body = self.lower_block(then_block);
                let else_body = match else_branch {
                    Some(ElseBranch::Block(b)) => self.lower_block(b),
                    Some(ElseBranch::ElseIf(inner)) => self.lower_stmt(inner).into_iter().collect(),
                    None => Vec::new(),
                };
                Some(PirStmt::If {
                    cond: cond_e,
                    then_body,
                    else_body,
                })
            }
            Stmt::Return { value, .. } => Some(PirStmt::Return(
                value.as_ref().map(|e| self.lower_expr(e).0),
            )),
            Stmt::Defer { expr, .. } => Some(PirStmt::Defer(self.lower_expr(expr).0)),
            Stmt::Yield { value, .. } => Some(PirStmt::Yield(self.lower_expr(value).0)),
            Stmt::Skip { .. } => Some(PirStmt::Skip),
            Stmt::Stop { .. } => Some(PirStmt::Stop),
            Stmt::Exit { message, .. } => {
                Some(PirStmt::Exit(message.as_ref().and_then(extract_plain_str)))
            }
            Stmt::Expr { expr, line } => self.lower_expr_stmt(expr, *line),
        }
    }

    fn try_lower_csv_load(&mut self, var_name: &str, expr: &Expr) -> Option<PirStmt> {
        let Expr::Or { left, action, .. } = expr else {
            return None;
        };
        let Expr::As {
            expr: read_expr,
            ty: prpl_syntax::ast::TypeExpr::List(elem_ty),
            ..
        } = left.as_ref()
        else {
            return None;
        };
        let prpl_syntax::ast::TypeExpr::Named { path: ty_path, .. } = elem_ty.as_ref() else {
            return None;
        };
        let Expr::Call { callee, args, .. } = read_expr.as_ref() else {
            return None;
        };
        if !matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "read") {
            return None;
        }
        let path = args.first().and_then(|(_, e)| extract_plain_str(e))?;
        let record_name = ty_path.last()?.clone();
        let exit_msg = match action {
            OrAction::Exit(Some(e)) => extract_plain_str(e).unwrap_or_else(|| "load failed".into()),
            _ => "load failed".into(),
        };
        self.vars.insert(
            var_name.to_owned(),
            Ty::List(Box::new(Ty::Record(record_name.clone()))),
        );
        Some(PirStmt::LoadCsv {
            var_name: var_name.to_owned(),
            record_name,
            path,
            exit_msg,
        })
    }

    fn lower_expr_stmt(&mut self, expr: &Expr, line: usize) -> Option<PirStmt> {
        match expr {
            Expr::Call { callee, args, .. } => {
                if let Expr::Ident { name, .. } = callee.as_ref() {
                    if name == "print" {
                        let mut parts = Vec::new();
                        for (idx, (_, e)) in args.iter().enumerate() {
                            if idx > 0 {
                                parts.push(PirPrintPart::Lit(" ".to_owned()));
                            }
                            parts.extend(self.lower_print_arg(e));
                        }
                        return Some(PirStmt::Print(parts));
                    }
                    if name == "assert" {
                        let cond = args
                            .first()
                            .map_or(PirExpr::Bool(false), |(_, e)| self.lower_expr(e).0);
                        let message = args
                            .get(1)
                            .and_then(|(_, e)| extract_plain_str(e))
                            .unwrap_or_else(|| "the condition is false".into());
                        return Some(PirStmt::Assert {
                            cond,
                            message,
                            line,
                        });
                    }
                }
                if let Expr::Field { value, field, .. } = callee.as_ref()
                    && let Expr::Ident { name, .. } = value.as_ref()
                    && name == "mem"
                    && field == "limit"
                {
                    return Some(self.lower_mem_limit(args));
                }
                Some(PirStmt::Expr(self.lower_expr(expr).0))
            }
            Expr::For { kind, body, .. } => self.lower_for(kind, body),
            _ => Some(PirStmt::Expr(self.lower_expr(expr).0)),
        }
    }

    fn lower_mem_limit(&mut self, args: &[(bool, Expr)]) -> PirStmt {
        let limit_bytes = match args.first() {
            Some((_, Expr::Int { value, .. })) => u64::try_from(*value).unwrap_or(65_536),
            _ => 65_536,
        };
        let body = match args.get(1) {
            Some((
                _,
                Expr::Lambda {
                    body: LambdaBody::Block(b),
                    ..
                },
            )) => self.lower_block(b),
            Some((
                _,
                Expr::Lambda {
                    body: LambdaBody::Expr(e),
                    ..
                },
            )) => {
                vec![PirStmt::Expr(self.lower_expr(e).0)]
            }
            _ => Vec::new(),
        };
        PirStmt::MemLimit { limit_bytes, body }
    }

    fn lower_for(&mut self, kind: &ForKind, body: &Block) -> Option<PirStmt> {
        match kind {
            ForKind::While(cond) => {
                let (c, _) = self.lower_expr(cond);
                Some(PirStmt::While {
                    cond: c,
                    body: self.lower_block(body),
                })
            }
            ForKind::Forever => Some(PirStmt::Forever {
                body: self.lower_block(body),
            }),
            ForKind::Each { pat, iter, cap } => {
                let Pattern::Ident(var) = pat else {
                    return None;
                };
                if let Expr::Range { start, end, .. } = iter.as_ref() {
                    let (s, _) = self.lower_expr(start);
                    let (e, _) = self.lower_expr(end);
                    let saved = self.vars.clone();
                    self.vars.insert(var.clone(), Ty::Int);
                    let b = self.lower_block(body);
                    self.vars = saved;
                    if let Some(cap_spec) = cap {
                        let cap_n = match cap_spec {
                            prpl_syntax::ast::CapSpec::Fixed(value) => {
                                usize::try_from(*value).unwrap_or(0)
                            }
                            prpl_syntax::ast::CapSpec::Auto => 0,
                        };
                        return Some(PirStmt::CapFor {
                            var: var.clone(),
                            start: s,
                            end: e,
                            cap: cap_n,
                            body: b,
                        });
                    }
                    return Some(PirStmt::ForRange {
                        var: var.clone(),
                        start: s,
                        end: e,
                        body: b,
                    });
                }
                if let Expr::Ident { name: list_var, .. } = iter.as_ref()
                    && let Some(Ty::List(elem)) = self.vars.get(list_var).cloned()
                    && let Ty::Record(record_name) = *elem
                {
                    let saved = self.vars.clone();
                    self.vars
                        .insert(var.clone(), Ty::Record(record_name.clone()));
                    let b = self.lower_block(body);
                    self.vars = saved;
                    return Some(PirStmt::ForRecordList {
                        var: var.clone(),
                        record_name,
                        list_var: list_var.clone(),
                        body: b,
                    });
                }
                None
            }
        }
    }

    fn lower_print_arg(&mut self, expr: &Expr) -> Vec<PirPrintPart> {
        if let Expr::Str { parts, .. } = expr {
            return parts
                .iter()
                .map(|p| match p {
                    StrPart::Literal(s) => PirPrintPart::Lit(s.clone()),
                    StrPart::Interp(inner) => {
                        let (e, ty) = self.lower_expr(inner);
                        PirPrintPart::Expr(e, ty)
                    }
                })
                .collect();
        }
        let (e, ty) = self.lower_expr(expr);
        vec![PirPrintPart::Expr(e, ty)]
    }

    fn lower_expr(&mut self, expr: &Expr) -> (PirExpr, Ty) {
        match expr {
            Expr::Int { value, .. } => (PirExpr::Int(*value), Ty::Int),
            Expr::Float { value, .. } => (PirExpr::Float(*value), Ty::Float),
            Expr::Bool { value, .. } => (PirExpr::Bool(*value), Ty::Bool),
            Expr::Str { .. } => (
                PirExpr::Text(extract_plain_str(expr).unwrap_or_default()),
                Ty::Text,
            ),
            Expr::Ident { name, .. } => {
                let ty = self.vars.get(name).cloned().unwrap_or(Ty::Int);
                (PirExpr::Var(name.clone(), ty.clone()), ty)
            }
            Expr::Field { value, field, .. } => self.lower_field(value, field),
            Expr::Unary { op, expr, .. } => {
                let (inner, ty) = self.lower_expr(expr);
                let out_ty = match op {
                    UnaryOp::Not => Ty::Bool,
                    UnaryOp::Neg => ty,
                };
                (
                    PirExpr::Unary {
                        op: *op,
                        expr: Box::new(inner),
                    },
                    out_ty,
                )
            }
            Expr::Binary {
                op, left, right, ..
            } => self.lower_binary(*op, left, right),
            Expr::Call { callee, args, .. } => self.lower_call(callee, args),
            Expr::Index { value, indices, .. } => {
                let (base, bty) = self.lower_expr(value);
                let idx_expr = match indices.first() {
                    Some(IndexItem::Single(e)) => self.lower_expr(e).0,
                    _ => PirExpr::Int(0),
                };
                let elem_ty = match bty {
                    Ty::List(e) => *e,
                    _ => Ty::Int,
                };
                (
                    PirExpr::Index {
                        base: Box::new(base),
                        index: Box::new(idx_expr),
                        ty: elem_ty.clone(),
                    },
                    elem_ty,
                )
            }
            Expr::Or { left, action, .. } => {
                let (lv, lty) = self.lower_expr(left);
                let fb = match action {
                    OrAction::Default(e) => self.lower_expr(e).0,
                    _ => PirExpr::Int(0),
                };
                (
                    PirExpr::OrElse {
                        left: Box::new(lv),
                        fallback: Box::new(fb),
                        ty: lty.clone(),
                    },
                    lty,
                )
            }
            _ => (PirExpr::Int(0), Ty::Unknown),
        }
    }

    fn lower_field(&self, value: &Expr, field: &str) -> (PirExpr, Ty) {
        if let Expr::Ident { name: base, .. } = value
            && let Some(Ty::Record(rec_name)) = self.vars.get(base).cloned()
            && let Some(schema) = self.checked.records.get(&rec_name)
            && let Some(f) = schema.fields.iter().find(|f| f.name == field)
        {
            return (
                PirExpr::Field {
                    base: base.clone(),
                    record_name: rec_name,
                    field: field.to_owned(),
                    ty: f.ty.clone(),
                },
                f.ty.clone(),
            );
        }
        (PirExpr::Int(0), Ty::Unknown)
    }

    fn lower_binary(&mut self, op: BinOp, left: &Expr, right: &Expr) -> (PirExpr, Ty) {
        let (l, lt) = self.lower_expr(left);
        let (r, _) = self.lower_expr(right);
        let ty = match op {
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => Ty::Bool,
            _ => lt,
        };
        (
            PirExpr::Binary {
                op,
                left: Box::new(l),
                right: Box::new(r),
                ty: ty.clone(),
            },
            ty,
        )
    }

    fn lower_call(&mut self, callee: &Expr, args: &[(bool, Expr)]) -> (PirExpr, Ty) {
        if let Expr::Ident { name, .. } = callee {
            if name == "len"
                && let Some((_, Expr::Ident { name: list_var, .. })) = args.first()
            {
                return (PirExpr::ListLen(list_var.clone()), Ty::Int);
            }
            let lowered_args: Vec<PirExpr> =
                args.iter().map(|(_, a)| self.lower_expr(a).0).collect();
            let ret_ty = match name.as_str() {
                "print" | "assert" | "sleep" => Ty::Void,
                "div" | "int" => Ty::Int,
                "float" => Ty::Float,
                other => self
                    .checked
                    .functions
                    .get(other)
                    .map_or(Ty::Int, |s| s.ret.clone()),
            };
            return (
                PirExpr::Call {
                    callee: name.clone(),
                    args: lowered_args,
                    ret_ty: ret_ty.clone(),
                },
                ret_ty,
            );
        }
        (PirExpr::Int(0), Ty::Unknown)
    }
}

fn body_may_wait(stmts: &[PirStmt]) -> bool {
    stmts.iter().any(|s| match s {
        PirStmt::Yield(_) | PirStmt::CapFor { .. } => true,
        PirStmt::If {
            then_body,
            else_body,
            ..
        } => body_may_wait(then_body) || body_may_wait(else_body),
        PirStmt::ForRange { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::MemLimit { body, .. } => body_may_wait(body),
        _ => false,
    })
}

fn extract_plain_str(expr: &Expr) -> Option<String> {
    if let Expr::Str { parts, .. } = expr {
        let mut s = String::new();
        for p in parts {
            if let StrPart::Literal(lit) = p {
                s.push_str(lit);
            }
        }
        Some(s)
    } else {
        None
    }
}
