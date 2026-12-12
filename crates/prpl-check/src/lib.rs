//! Static type, unit, shape, taint, compliance, memory-boundary, and level checker
//! for PRPL (`S-LVL-1..4`, `S-TYP-1..35`, `S-CHK-1..8`, `S-CMP-1..6`, `S-SEC-1..5`,
//! `S-SET-1..8`, `S-MEM-14..23`, `S-EXE-3`).

pub mod cluster;
pub mod compliance;
pub mod levels;
pub mod memory;
pub mod soundness;
pub mod units;

pub use cluster::{
    ClusterConfig, ClusterMemory, ClusterOtel, ClusterScheduler, StageConfig, parse_budget_bytes,
    parse_cluster_toml, validate_cluster_config,
};
pub use compliance::{
    AstMetadata, EscapeHatchRecord, FnMetadata, ast_metadata_to_json, callee_dotted_name,
    check_compliance_and_security, check_compliance_and_security_at_level, summarize_metrics,
};
pub use levels::check_level_gates;
pub use memory::{MemoryCheckResult, WaitKind, check_memory_boundaries};
pub use soundness::{
    CanonicalRecordLayout, OverloadCandidate, OverloadSpecificity, SoundTy, check_soundness_passes,
    compute_record_layouts, detect_recursive_types, generic_instantiation_error,
    is_type_compatible, resolve_overload,
};
pub use units::{ArrayShape, ShapeDim, UnitDim};

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    BinOp, Block, ElseBranch, Expr, FnDecl, ForKind, IndexItem, IsTarget, Item, LambdaBody,
    LimitBound, ListPatItem, OrAction, Pattern, Program, RecPatField, RecordFieldInit, Stmt,
    StrPart, TypeDecl, TypeExpr, UnaryOp,
};
use std::collections::BTreeMap;

/// Static type representation inferred by `prpl-check`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Ty {
    /// 64-bit signed integer (`int`).
    Int,
    /// 64-bit IEEE 754 float (`float`).
    Float,
    /// UTF-8 string (`text`).
    Text,
    /// Boolean (`bool`).
    Bool,
    /// Unit/empty type (`void`).
    Void,
    /// Opaque external data (`read(...)`) that MUST pass through `as T`.
    Data,
    /// Named record type.
    Record(String),
    /// Homogeneous list `T[]`.
    List(Box<Ty>),
    /// Fallible result `T or ValidationError`.
    Result(Box<Ty>),
    /// Error placeholder preventing cascading diagnostics.
    Unknown,
}

/// Checked field metadata for a record type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldInfo {
    /// Field name.
    pub name: String,
    /// Resolved field type.
    pub ty: Ty,
    /// Optional numeric or text length lower bound.
    pub min_bound: Option<i64>,
    /// Optional numeric or text length upper bound.
    pub max_bound: Option<i64>,
    /// Optional default string literal.
    pub default_text: Option<String>,
    /// Optional default integer literal.
    pub default_int: Option<i64>,
}

/// Checked record schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSchema {
    /// Type name.
    pub name: String,
    /// Fields in canonical order.
    pub fields: Vec<FieldInfo>,
}

/// Checked function signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnSig {
    /// Parameter types.
    pub params: Vec<Ty>,
    /// Return type.
    pub ret: Ty,
}

/// Complete result of checking a PRPL program.
#[derive(Debug, Clone, Default)]
pub struct CheckResult {
    /// Resolved record schemas keyed by type name.
    pub records: BTreeMap<String, RecordSchema>,
    /// Resolved function signatures keyed by function name.
    pub functions: BTreeMap<String, FnSig>,
    /// Static diagnostics emitted before any code runs.
    pub diags: Vec<Diagnostic>,
}

/// Statically check a parsed PRPL `Program`.
pub fn check_program(program: &Program, file: &str) -> CheckResult {
    let mut checker = Checker::new(file);
    checker.collect_decls(program);
    checker.check_items(program);
    checker.result
}

#[derive(Debug, Clone)]
struct Binding {
    ty: Ty,
    is_mut: bool,
    decl_line: usize,
    lambda_depth: usize,
    loop_depth: usize,
}

struct Checker<'a> {
    file: &'a str,
    scopes: Vec<BTreeMap<String, Binding>>,
    current_ret: Option<Ty>,
    loop_depth: usize,
    value_loop_depth: usize,
    in_generator: bool,
    lambda_depth: usize,
    enum_variants: std::collections::BTreeSet<String>,
    result: CheckResult,
}

impl<'a> Checker<'a> {
    fn new(file: &'a str) -> Self {
        Self {
            file,
            scopes: vec![BTreeMap::new()],
            current_ret: None,
            loop_depth: 0,
            value_loop_depth: 0,
            in_generator: false,
            lambda_depth: 0,
            enum_variants: std::collections::BTreeSet::new(),
            result: CheckResult::default(),
        }
    }

    fn collect_decls(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Use { path, line } => {
                    let mod_name = path
                        .rsplit('/')
                        .next()
                        .unwrap_or(path)
                        .split('@')
                        .next()
                        .unwrap_or(path);
                    self.bind(mod_name, Ty::Unknown, false, *line);
                }
                Item::TypeDecl(td) => {
                    self.register_type(td);
                    self.bind(&td.name, Ty::Unknown, false, td.line);
                }
                Item::EnumDecl(ed) => {
                    self.bind(&ed.name, Ty::Unknown, false, ed.line);
                    for v in &ed.variants {
                        self.enum_variants.insert(v.name.clone());
                    }
                }
                Item::FnDecl(fd) => self.register_fn(fd),
                Item::ExternDecl(ex) => {
                    let params = ex.params.iter().map(|p| self.resolve_type(&p.ty)).collect();
                    let ret = ex
                        .ret
                        .as_ref()
                        .map_or(Ty::Void, |r| self.resolve_type(&r.ok_ty));
                    self.result
                        .functions
                        .insert(ex.name.clone(), FnSig { params, ret });
                }
                Item::Export { item, .. } => match item.as_ref() {
                    Item::TypeDecl(td) => {
                        self.register_type(td);
                        self.bind(&td.name, Ty::Unknown, false, td.line);
                    }
                    Item::EnumDecl(ed) => {
                        self.bind(&ed.name, Ty::Unknown, false, ed.line);
                        for v in &ed.variants {
                            self.enum_variants.insert(v.name.clone());
                        }
                    }
                    Item::FnDecl(fd) => self.register_fn(fd),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn register_type(&mut self, td: &TypeDecl) {
        if let TypeExpr::Record(fields) = &td.ty {
            let mut infos = Vec::new();
            for f in fields {
                let (ty, min_bound, max_bound) = self.resolve_type_with_bounds(&f.ty);
                let default_text = match &f.default {
                    Some(Expr::Str { parts, .. }) => Some(
                        parts
                            .iter()
                            .filter_map(|p| match p {
                                StrPart::Literal(s) => Some(s.as_str()),
                                StrPart::Interp(_) => None,
                            })
                            .collect::<String>(),
                    ),
                    _ => None,
                };
                let default_int = match &f.default {
                    Some(Expr::Int { value, .. }) => Some(*value),
                    _ => None,
                };
                infos.push(FieldInfo {
                    name: f.name.clone(),
                    ty,
                    min_bound,
                    max_bound,
                    default_text,
                    default_int,
                });
            }
            self.result.records.insert(
                td.name.clone(),
                RecordSchema {
                    name: td.name.clone(),
                    fields: infos,
                },
            );
        }
    }

    fn register_fn(&mut self, fd: &FnDecl) {
        let params: Vec<Ty> = fd.params.iter().map(|p| self.resolve_type(&p.ty)).collect();
        let ret = fd
            .ret
            .as_ref()
            .map_or(Ty::Void, |r| self.resolve_type(&r.ok_ty));
        if let Some(prev) = self.result.functions.get(&fd.name)
            && prev.params == params
        {
            self.result.diags.push(Diagnostic::error(
                "E054",
                self.file,
                fd.line,
                format!("duplicate function '{}'", fd.name),
                "Two functions in one package cannot share the same signature.",
                "Rename one function or change its first parameter type.",
            ));
            return;
        }
        self.result
            .functions
            .insert(fd.name.clone(), FnSig { params, ret });
    }

    fn resolve_type(&self, te: &TypeExpr) -> Ty {
        self.resolve_type_with_bounds(te).0
    }

    fn resolve_type_with_bounds(&self, te: &TypeExpr) -> (Ty, Option<i64>, Option<i64>) {
        match te {
            TypeExpr::Limits { base, lo, hi, .. } => {
                let base_ty = self.resolve_type(base);
                let min_b = match lo {
                    Some(LimitBound::Int(v)) => Some(*v),
                    _ => None,
                };
                let max_b = match hi {
                    Some(LimitBound::Int(v)) => Some(*v),
                    _ => None,
                };
                (base_ty, min_b, max_b)
            }
            TypeExpr::List(elem) => (Ty::List(Box::new(self.resolve_type(elem))), None, None),
            TypeExpr::Named { path, .. } => {
                let name = path.last().map_or("", String::as_str);
                let ty = match name {
                    "int" | "i64" | "i32" | "u64" | "u32" | "usize" => Ty::Int,
                    "float" | "f64" | "f32" => Ty::Float,
                    "text" => Ty::Text,
                    "bool" => Ty::Bool,
                    "void" => Ty::Void,
                    other if self.result.records.contains_key(other) => {
                        Ty::Record(other.to_owned())
                    }
                    _ => Ty::Unknown,
                };
                (ty, None, None)
            }
            _ => (Ty::Unknown, None, None),
        }
    }

    fn check_items(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::FnDecl(fd) => self.check_fn(fd),
                Item::Export { item, .. } => {
                    if let Item::FnDecl(fd) = item.as_ref() {
                        self.check_fn(fd);
                    }
                }
                Item::TestDecl(td) => {
                    let is_unit = !td
                        .decorators
                        .iter()
                        .any(|d| matches!(d.name.as_str(), "integration" | "e2e"));
                    if is_unit {
                        self.check_unit_test_tier(&td.body, &td.name);
                    }
                    self.push_scope();
                    self.check_block(&td.body);
                    self.pop_scope();
                }
                Item::Stmt(stmt) => self.check_stmt(stmt),
                _ => {}
            }
        }
    }

    fn check_fn(&mut self, fd: &FnDecl) {
        let is_yield_gen = fd.ret.as_ref().is_some_and(|r| r.is_yield);
        let prev_gen = self.in_generator;
        self.in_generator = is_yield_gen;
        let ret_ty = fd
            .ret
            .as_ref()
            .map_or(Ty::Void, |r| self.resolve_type(&r.ok_ty));
        let prev_ret = self.current_ret.replace(ret_ty.clone());
        self.push_scope();
        for param in &fd.params {
            let ty = self.resolve_type(&param.ty);
            self.bind_pattern(&param.pat, ty, param.is_mut, param.line);
        }
        self.check_block(&fd.body);
        if !is_yield_gen
            && ret_ty != Ty::Void
            && !block_always_returns(&fd.body)
            && !block_ends_with_is_chain(&fd.body)
        {
            self.result.diags.push(Diagnostic::error(
                "E007",
                self.file,
                fd.line,
                format!("function '{}' can end without return", fd.name),
                "Every path in a typed function must return a value.",
                "Add a return statement at the end of the function.",
            ));
        }
        self.pop_scope();
        self.current_ret = prev_ret;
        self.in_generator = prev_gen;
    }

    fn check_block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.check_stmt(stmt);
            // Flow narrowing after early-returning `if x is Error/null { return ... }`
            if let Stmt::If {
                cond: Expr::Is { expr, .. },
                then_block,
                ..
            } = stmt
                && block_always_returns(then_block)
                && let Expr::Ident { name, line } = expr.as_ref()
                && let Some(binding) = self.lookup(name).cloned()
                && let Ty::Result(ok) = binding.ty
            {
                self.bind(name, *ok, binding.is_mut, *line);
            }
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                is_mut,
                pat,
                ty,
                value,
                line,
                ..
            } => {
                let val_ty = self.check_expr(value);
                let final_ty = ty.as_ref().map_or(val_ty, |t| self.resolve_type(t));
                self.bind_pattern(pat, final_ty, *is_mut, *line);
            }
            Stmt::Assign {
                target,
                value,
                line,
                ..
            } => self.check_assign(target, value, *line),
            Stmt::If {
                cond,
                then_block,
                else_branch,
                line,
            } => self.check_if(cond, then_block, else_branch.as_ref(), *line),
            Stmt::Return { value, line } => self.check_return(value.as_ref(), *line),
            Stmt::Expr {
                expr: Expr::For { kind, body, .. },
                ..
            } => {
                let _ = self.check_for(kind, body, false);
            }
            Stmt::Expr { expr, .. } | Stmt::Defer { expr, .. } => {
                let _ = self.check_expr(expr);
            }
            Stmt::Yield { value, line } => {
                if !self.in_generator && self.value_loop_depth == 0 {
                    self.result.diags.push(Diagnostic::error(
                        "E032",
                        self.file,
                        *line,
                        "yield has no place to go",
                        "yield works in a generator or in a for loop used as a value.",
                        "Use the loop as a value: let xs = for ...",
                    ));
                }
                let _ = self.check_expr(value);
            }
            Stmt::Exit { message, .. } => {
                if let Some(m) = message {
                    let _ = self.check_expr(m);
                }
            }
            Stmt::Skip { line } => {
                if self.loop_depth == 0 {
                    self.result.diags.push(Diagnostic::error(
                        "E031",
                        self.file,
                        *line,
                        "skip is outside a loop",
                        "skip only works inside for.",
                        "Remove it, or use return.",
                    ));
                }
            }
            Stmt::Stop { line } => {
                if self.loop_depth == 0 {
                    self.result.diags.push(Diagnostic::error(
                        "E031",
                        self.file,
                        *line,
                        "stop is outside a loop",
                        "stop only works inside for.",
                        "Remove it, or use return.",
                    ));
                }
            }
        }
    }

    fn check_assign(&mut self, target: &Expr, value: &Expr, line: usize) {
        if let Some(root_name) = assign_root_name(target)
            && let Some(binding) = self.lookup(root_name).cloned()
        {
            if self.lambda_depth > binding.lambda_depth {
                self.result.diags.push(Diagnostic::error(
                    "E003",
                    self.file,
                    line,
                    format!("{root_name} cannot change inside a short function"),
                    "A short function copies the values it uses.",
                    "Return the new value instead of changing it.",
                ));
            } else if !binding.is_mut {
                let diag = Diagnostic::error(
                    "E003",
                    self.file,
                    line,
                    format!("{root_name} cannot change"),
                    format!("You made {root_name} with let. A let value stays the same."),
                    format!("on line {}, write let mut {root_name}", binding.decl_line),
                )
                .with_patch(
                    binding.decl_line,
                    format!("let {root_name}"),
                    format!("let mut {root_name}"),
                );
                self.result.diags.push(diag);
            } else if self.loop_depth > binding.loop_depth && expr_allocates_heap(value) {
                self.result.diags.push(Diagnostic::warning(
                    "W003",
                    self.file,
                    line,
                    format!("each round of this loop keeps a new value of {root_name} in memory"),
                    "A loop assigning a new record, list, or text to an outer let mut keeps older copies alive.",
                    "Update fields in place or limit memory with mem.limit.",
                ));
            }
        }
        let _ = self.check_expr(target);
        let _ = self.check_expr(value);
    }

    fn check_if(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
        line: usize,
    ) {
        let cond_ty = self.check_expr(cond);
        if cond_ty != Ty::Bool && cond_ty != Ty::Unknown {
            self.result.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "if condition must be bool",
                "PRPL requires an explicit true or false condition.",
                "Write a comparison like x > 0.",
            ));
        }
        self.push_scope();
        self.bind_is_cond(cond, line);
        self.check_block(then_block);
        self.pop_scope();
        if let Some(eb) = else_branch {
            match eb {
                ElseBranch::ElseIf(inner) => self.check_stmt(inner),
                ElseBranch::Block(blk) => {
                    self.push_scope();
                    self.check_block(blk);
                    self.pop_scope();
                }
            }
        }
    }

    fn check_return(&mut self, value: Option<&Expr>, line: usize) {
        let got = value.map_or(Ty::Void, |e| self.check_expr(e));
        if let Some(expected) = &self.current_ret
            && !types_compatible(&got, expected)
        {
            self.result.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "return value has wrong type",
                "The returned value does not match the function return type.",
                "Return a value of the declared type.",
            ));
        }
    }

    #[allow(clippy::too_many_lines)]
    fn check_expr(&mut self, expr: &Expr) -> Ty {
        match expr {
            Expr::Int { .. } => Ty::Int,
            Expr::Float { .. } => Ty::Float,
            Expr::Bool { .. } => Ty::Bool,
            Expr::Str { parts, .. } => {
                for p in parts {
                    if let StrPart::Interp(inner) = p {
                        let _ = self.check_expr(inner);
                    }
                }
                Ty::Text
            }
            Expr::Ident { name, line } => self.check_ident(name, *line),
            Expr::Unary { op, expr, .. } => {
                let t = self.check_expr(expr);
                match op {
                    UnaryOp::Not => Ty::Bool,
                    UnaryOp::Neg => t,
                }
            }
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.check_binary(*op, left, right, *line),
            Expr::Range { start, end, .. } => {
                let _ = self.check_expr(start);
                let _ = self.check_expr(end);
                Ty::List(Box::new(Ty::Int))
            }
            Expr::As { expr, ty, .. } => {
                let _ = self.check_expr(expr);
                Ty::Result(Box::new(self.resolve_type(ty)))
            }
            Expr::Is { expr, .. } => {
                let _ = self.check_expr(expr);
                Ty::Bool
            }
            Expr::Or { left, action, line } => self.check_or(left, action, *line),
            Expr::List { items, .. } => {
                let mut elem_ty = Ty::Unknown;
                for (_, item) in items {
                    let t = self.check_expr(item);
                    if elem_ty == Ty::Unknown {
                        elem_ty = t;
                    }
                }
                Ty::List(Box::new(elem_ty))
            }
            Expr::Record { fields, .. } => {
                for f in fields {
                    match f {
                        RecordFieldInit::Spread(e) | RecordFieldInit::Field { value: e, .. } => {
                            let _ = self.check_expr(e);
                        }
                    }
                }
                Ty::Unknown
            }
            Expr::Pipe { left, right, .. } => {
                let _ = self.check_expr(left);
                self.check_expr(right)
            }
            Expr::Index { value, indices, .. } => {
                let base_ty = self.check_expr(value);
                for idx in indices {
                    match idx {
                        IndexItem::Single(e) => {
                            let _ = self.check_expr(e);
                        }
                        IndexItem::Slice { start, end, .. } => {
                            if let Some(s) = start {
                                let _ = self.check_expr(s);
                            }
                            if let Some(e) = end {
                                let _ = self.check_expr(e);
                            }
                        }
                    }
                }
                let has_slice = indices
                    .iter()
                    .any(|idx| matches!(idx, IndexItem::Slice { .. }));
                match base_ty {
                    Ty::List(_) if has_slice => base_ty,
                    Ty::List(elem) => *elem,
                    Ty::Text => Ty::Text,
                    _ => Ty::Unknown,
                }
            }
            Expr::Lambda { params, body, line } => {
                let prev_loop = self.loop_depth;
                let prev_val_loop = self.value_loop_depth;
                self.lambda_depth += 1;
                self.loop_depth = 0;
                self.value_loop_depth = 0;
                self.push_scope();
                for (pat, ty) in params {
                    let pty = ty.as_ref().map_or(Ty::Unknown, |t| self.resolve_type(t));
                    self.bind_pattern(pat, pty, false, *line);
                }
                match body {
                    LambdaBody::Expr(e) => {
                        let _ = self.check_expr(e);
                    }
                    LambdaBody::Block(b) => self.check_block(b),
                }
                self.pop_scope();
                self.lambda_depth -= 1;
                self.loop_depth = prev_loop;
                self.value_loop_depth = prev_val_loop;
                Ty::Unknown
            }
            Expr::Call { callee, args, .. } => self.check_call(callee, args),
            Expr::Field { value, field, line } => self.check_field(value, field, *line),
            Expr::For { kind, body, .. } => self.check_for(kind, body, true),
            Expr::Null { .. } => Ty::Unknown,
        }
    }

    fn check_ident(&mut self, name: &str, line: usize) -> Ty {
        if let Some(b) = self.lookup(name) {
            return b.ty.clone();
        }
        if self.result.functions.contains_key(name) {
            return Ty::Unknown;
        }
        self.result.diags.push(Diagnostic::error(
            "E002",
            self.file,
            line,
            format!("unknown name '{name}'"),
            "No value or function has this name in scope.",
            "Declare it with let or check the spelling.",
        ));
        Ty::Unknown
    }

    fn check_or(&mut self, left: &Expr, action: &OrAction, line: usize) -> Ty {
        let left_ty = self.check_expr(left);
        match action {
            OrAction::Default(def) => {
                let _ = self.check_expr(def);
            }
            OrAction::Exit(Some(msg)) | OrAction::Return(Some(msg)) => {
                let _ = self.check_expr(msg);
            }
            OrAction::Skip | OrAction::Stop if self.loop_depth == 0 && self.lambda_depth == 0 => {
                let kw = if matches!(action, OrAction::Skip) {
                    "skip"
                } else {
                    "stop"
                };
                self.result.diags.push(Diagnostic::error(
                    "E031",
                    self.file,
                    line,
                    format!("or {kw} is outside a loop"),
                    format!("{kw} only works inside for."),
                    "Use or return, or or exit.",
                ));
            }
            _ => {}
        }
        match left_ty {
            Ty::Result(ok) => *ok,
            other => other,
        }
    }

    fn check_for(&mut self, kind: &ForKind, body: &Block, as_value: bool) -> Ty {
        self.push_scope();
        self.loop_depth += 1;
        if as_value {
            self.value_loop_depth += 1;
        }
        match kind {
            ForKind::Each { pat, iter, .. } => {
                let iter_ty = self.check_expr(iter);
                let elem_ty = match iter_ty {
                    Ty::List(inner) => *inner,
                    Ty::Text => Ty::Text,
                    _ => Ty::Unknown,
                };
                self.bind_pattern(pat, elem_ty, false, body.line);
            }
            ForKind::While(cond) => {
                let _ = self.check_expr(cond);
            }
            ForKind::Forever => {}
        }
        self.check_block(body);
        if as_value {
            self.value_loop_depth -= 1;
        }
        self.loop_depth -= 1;
        self.pop_scope();
        if block_has_yield(body) {
            Ty::List(Box::new(Ty::Unknown))
        } else {
            Ty::Void
        }
    }

    fn check_binary(&mut self, op: BinOp, left: &Expr, right: &Expr, line: usize) -> Ty {
        let lt = self.check_expr(left);
        let rt = self.check_expr(right);
        if matches!((&lt, &rt), (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int)) && op != BinOp::Pow {
            self.result.diags.push(Diagnostic::error(
                "E010",
                self.file,
                line,
                "int and float cannot mix",
                "PRPL never converts numbers silently.",
                "Convert explicitly with float(n) or int(x).",
            ));
            return Ty::Unknown;
        }
        if op == BinOp::Div && lt == Ty::Int && rt == Ty::Int {
            self.result.diags.push(Diagnostic::error(
                "E009",
                self.file,
                line,
                "int / int is not allowed",
                "Slash division is for float values only.",
                "Use div(a, b) for whole-number division.",
            ));
            return Ty::Unknown;
        }
        match op {
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => Ty::Bool,
            _ => lt,
        }
    }

    fn check_call(&mut self, callee: &Expr, args: &[(bool, Expr)]) -> Ty {
        for (_, a) in args {
            let _ = self.check_expr(a);
        }
        if let Expr::Ident { name, line } = callee {
            if self.enum_variants.contains(name)
                && self.lookup(name).is_none()
                && !self.result.functions.contains_key(name)
            {
                self.result.diags.push(Diagnostic::error(
                    "E002",
                    self.file,
                    *line,
                    format!("{name} is not defined"),
                    "Enum variants must be written with their enum name.",
                    format!("Write EnumName.{name}(...) instead."),
                ));
                return Ty::Unknown;
            }
            return match name.as_str() {
                "print" | "assert" => Ty::Void,
                "read" => Ty::Data,
                "read_lines" | "read_chunks" => Ty::List(Box::new(Ty::Text)),
                "len" | "byte_len" | "div" | "int" | "now_ms" | "now_ns" => Ty::Int,
                "float" => Ty::Float,
                other => self
                    .result
                    .functions
                    .get(other)
                    .map_or(Ty::Unknown, |s| s.ret.clone()),
            };
        }
        if let Expr::Field { value, field, .. } = callee {
            let base_ty = self.check_expr(value);
            return infer_value_method_ty(&base_ty, field);
        }
        Ty::Unknown
    }

    fn check_field(&mut self, value: &Expr, field: &str, line: usize) -> Ty {
        let base_ty = self.check_expr(value);
        if let Ty::Record(rec_name) = &base_ty
            && let Some(schema) = self.result.records.get(rec_name)
        {
            if let Some(f) = schema.fields.iter().find(|f| f.name == field) {
                return f.ty.clone();
            }
            if matches!(field, "keys" | "values" | "len") {
                return infer_value_attr_ty(&base_ty, field);
            }
            self.result.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                format!("record '{rec_name}' has no field '{field}'"),
                "Only declared fields can be read from a record.",
                "Check the field name in the type declaration.",
            ));
            return Ty::Unknown;
        }
        infer_value_attr_ty(&base_ty, field)
    }

    fn bind_pattern(&mut self, pat: &Pattern, ty: Ty, is_mut: bool, line: usize) {
        match pat {
            Pattern::Ident(name) if name != "_" => self.bind(name, ty, is_mut, line),
            Pattern::Ident(_) => {}
            Pattern::Record(fields) => {
                let rec_schema = match &ty {
                    Ty::Record(rname) => self.result.records.get(rname).cloned(),
                    _ => None,
                };
                for f in fields {
                    match f {
                        RecPatField::Rest(name) if name != "_" => {
                            self.bind(name, ty.clone(), is_mut, line);
                        }
                        RecPatField::Rest(_) => {}
                        RecPatField::Field { name, pat, default } => {
                            if let Some(d) = default {
                                let _ = self.check_expr(d);
                            }
                            let field_ty = rec_schema
                                .as_ref()
                                .and_then(|s| s.fields.iter().find(|fi| fi.name == *name))
                                .map_or(Ty::Unknown, |fi| fi.ty.clone());
                            self.bind_pattern(pat, field_ty, is_mut, line);
                        }
                    }
                }
            }
            Pattern::List(items) => {
                let elem_ty = match ty {
                    Ty::List(inner) => *inner,
                    _ => Ty::Unknown,
                };
                for item in items {
                    match item {
                        ListPatItem::Rest(name) if name != "_" => {
                            self.bind(name, Ty::List(Box::new(elem_ty.clone())), is_mut, line);
                        }
                        ListPatItem::Rest(_) => {}
                        ListPatItem::Item { pat, default } => {
                            if let Some(d) = default {
                                let _ = self.check_expr(d);
                            }
                            self.bind_pattern(pat, elem_ty.clone(), is_mut, line);
                        }
                    }
                }
            }
        }
    }

    fn bind_is_cond(&mut self, cond: &Expr, line: usize) {
        match cond {
            Expr::Is {
                target: IsTarget::Named { bindings, .. },
                ..
            } => {
                for b in bindings {
                    self.bind_pattern(b, Ty::Unknown, false, line);
                }
            }
            Expr::Binary {
                op: BinOp::And,
                left,
                right,
                ..
            } => {
                self.bind_is_cond(left, line);
                self.bind_is_cond(right, line);
            }
            _ => {}
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn check_unit_test_tier(&mut self, block: &Block, test_name: &str) {
        for s in &block.stmts {
            self.check_unit_stmt(s, test_name);
        }
    }

    fn check_unit_stmt(&mut self, stmt: &Stmt, test_name: &str) {
        match stmt {
            Stmt::Let { value: e, .. }
            | Stmt::Expr { expr: e, .. }
            | Stmt::Assign { value: e, .. }
            | Stmt::Return { value: Some(e), .. } => self.check_unit_expr(e, test_name),
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.check_unit_expr(cond, test_name);
                self.check_unit_test_tier(then_block, test_name);
                if let Some(ElseBranch::Block(b)) = else_branch {
                    self.check_unit_test_tier(b, test_name);
                } else if let Some(ElseBranch::ElseIf(inner)) = else_branch {
                    self.check_unit_stmt(inner, test_name);
                }
            }
            _ => {}
        }
    }

    fn check_unit_expr(&mut self, expr: &Expr, test_name: &str) {
        match expr {
            Expr::Call { callee, args, line } => {
                if let Some(name) = callee_dotted_name(callee)
                    && name == "testing.run"
                {
                    self.result.diags.push(Diagnostic::error(
                        "E043",
                        self.file,
                        *line,
                        format!(
                            "testing.run starts a program, so the test \"{test_name}\" must be marked @e2e"
                        ),
                        "Unit tests cannot start external programs.",
                        "Add @e2e above the test block.",
                    ));
                }
                for (_, a) in args {
                    self.check_unit_expr(a, test_name);
                }
            }
            Expr::Or { left, .. }
            | Expr::As { expr: left, .. }
            | Expr::Unary { expr: left, .. } => {
                self.check_unit_expr(left, test_name);
            }
            Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
                self.check_unit_expr(left, test_name);
                self.check_unit_expr(right, test_name);
            }
            Expr::For { body, .. } => self.check_unit_test_tier(body, test_name),
            _ => {}
        }
    }

    fn bind(&mut self, name: &str, ty: Ty, is_mut: bool, decl_line: usize) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name.to_owned(),
                Binding {
                    ty,
                    is_mut,
                    decl_line,
                    lambda_depth: self.lambda_depth,
                    loop_depth: self.loop_depth,
                },
            );
        }
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }
}

fn types_compatible(got: &Ty, expected: &Ty) -> bool {
    if *got == Ty::Unknown || *expected == Ty::Unknown || got == expected {
        return true;
    }
    match (got, expected) {
        (Ty::List(a), Ty::List(b)) | (Ty::Result(a), Ty::Result(b)) => types_compatible(a, b),
        (a, Ty::Result(b)) => types_compatible(a, b),
        _ => false,
    }
}

fn block_has_yield(block: &Block) -> bool {
    block.stmts.iter().any(|s| match s {
        Stmt::Yield { .. } => true,
        Stmt::If {
            then_block,
            else_branch,
            ..
        } => {
            block_has_yield(then_block)
                || match else_branch {
                    Some(ElseBranch::Block(b)) => block_has_yield(b),
                    _ => false,
                }
        }
        _ => false,
    })
}

fn block_ends_with_is_chain(block: &Block) -> bool {
    block.stmts.iter().any(|s| {
        matches!(
            s,
            Stmt::If {
                cond: Expr::Is { .. },
                then_block,
                ..
            } if block_always_returns(then_block)
        )
    })
}

fn block_always_returns(block: &Block) -> bool {
    block.stmts.iter().any(|s| match s {
        Stmt::Return { .. } | Stmt::Exit { .. } => true,
        Stmt::If {
            then_block,
            else_branch: Some(ElseBranch::Block(else_blk)),
            ..
        } => block_always_returns(then_block) && block_always_returns(else_blk),
        _ => false,
    })
}

fn assign_root_name(target: &Expr) -> Option<&str> {
    let mut cur = target;
    loop {
        match cur {
            Expr::Ident { name, .. } => return Some(name.as_str()),
            Expr::Field { value, .. } | Expr::Index { value, .. } => cur = value,
            _ => return None,
        }
    }
}

fn expr_allocates_heap(expr: &Expr) -> bool {
    match expr {
        Expr::Record { .. } | Expr::List { .. } => true,
        Expr::Str { parts, .. } => parts.iter().any(|p| matches!(p, StrPart::Interp(_))),
        _ => false,
    }
}

fn infer_value_attr_ty(base_ty: &Ty, field: &str) -> Ty {
    match field {
        "len" | "byte_len" | "sign" | "floor" | "ceil" | "round" => Ty::Int,
        "is_empty" | "is_even" | "is_odd" | "is_finite" | "is_nan" => Ty::Bool,
        "chars" | "lines" | "keys" => Ty::List(Box::new(Ty::Text)),
        "values" => Ty::List(Box::new(Ty::Unknown)),
        "abs" => base_ty.clone(),
        "first" | "last" => match base_ty {
            Ty::List(elem) => (**elem).clone(),
            _ => Ty::Unknown,
        },
        _ => Ty::Unknown,
    }
}

fn infer_value_method_ty(base_ty: &Ty, method: &str) -> Ty {
    match method {
        "len" | "byte_len" | "index_of" | "floor" | "ceil" | "round" | "to_int" => Ty::Int,
        "to_float" | "sqrt" => Ty::Float,
        "is_empty" | "contains" | "includes" | "starts_with" | "ends_with" | "some" | "any"
        | "every" | "all" | "has" => Ty::Bool,
        "upper" | "lower" | "trim" | "replace" | "join" | "repeat" | "to_text" => Ty::Text,
        "split" | "chars" | "lines" | "chunks" | "keys" => Ty::List(Box::new(Ty::Text)),
        "slice" | "take" | "drop" | "reverse" | "sort" | "unique" | "filter" | "push"
        | "concat" | "abs" | "min" | "max" | "clamp" => base_ty.clone(),
        "first" | "last" | "get" | "find" => match base_ty {
            Ty::List(elem) => (**elem).clone(),
            _ => Ty::Unknown,
        },
        "map" | "chunk" | "flatten" | "flat" | "enumerate" | "zip" | "values" | "entries" => {
            Ty::List(Box::new(Ty::Unknown))
        }
        _ => Ty::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_syntax::parse;

    #[test]
    fn checks_01_adults_cleanly() {
        let src = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/01_adults.prpl"),
        )
        .expect("read example");
        let parsed = parse(&src, "01_adults.prpl");
        assert!(parsed.diags.is_empty());
        let checked = check_program(&parsed.program, "01_adults.prpl");
        assert!(checked.diags.is_empty(), "diags: {:?}", checked.diags);
        assert!(checked.records.contains_key("Person"));
    }

    #[test]
    fn catches_e003_e009_e010_and_provides_fix_patch() {
        let src = "let x = 1\nx += 1\nlet a = 1 / 2\nlet b = 1 + 2.0\n";
        let parsed = parse(src, "bad.prpl");
        let checked = check_program(&parsed.program, "bad.prpl");
        let codes: Vec<&str> = checked.diags.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"E003"));
        assert!(codes.contains(&"E009"));
        assert!(codes.contains(&"E010"));
        let e003 = checked
            .diags
            .iter()
            .find(|d| d.code == "E003")
            .expect("E003");
        assert_eq!(e003.patch.len(), 1);
    }
}
