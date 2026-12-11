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
    check_compliance_and_security, summarize_metrics,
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
    BinOp, Block, ElseBranch, Expr, FnDecl, ForKind, Item, LimitBound, OrAction, Pattern, Program,
    Stmt, StrPart, TypeDecl, TypeExpr, UnaryOp,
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
}

struct Checker<'a> {
    file: &'a str,
    scopes: Vec<BTreeMap<String, Binding>>,
    current_ret: Option<Ty>,
    result: CheckResult,
}

impl<'a> Checker<'a> {
    fn new(file: &'a str) -> Self {
        Self {
            file,
            scopes: vec![BTreeMap::new()],
            current_ret: None,
            result: CheckResult::default(),
        }
    }

    fn collect_decls(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::TypeDecl(td) => self.register_type(td),
                Item::FnDecl(fd) => self.register_fn(fd),
                Item::Export { item, .. } => match item.as_ref() {
                    Item::TypeDecl(td) => self.register_type(td),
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
        if self.result.functions.contains_key(&fd.name) {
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
        let params = fd.params.iter().map(|p| self.resolve_type(&p.ty)).collect();
        let ret = fd
            .ret
            .as_ref()
            .map_or(Ty::Void, |r| self.resolve_type(&r.ok_ty));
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
        let sig = self.result.functions.get(&fd.name).cloned();
        let ret_ty = sig.as_ref().map_or(Ty::Void, |s| s.ret.clone());
        let prev_ret = self.current_ret.replace(ret_ty.clone());
        self.push_scope();
        for param in &fd.params {
            if let Pattern::Ident(name) = &param.pat {
                let ty = self.resolve_type(&param.ty);
                self.bind(name, ty, param.is_mut, param.line);
            }
        }
        self.check_block(&fd.body);
        if ret_ty != Ty::Void && !block_always_returns(&fd.body) {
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
    }

    fn check_block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.check_stmt(stmt);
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
                if let Pattern::Ident(name) = pat {
                    self.bind(name, final_ty, *is_mut, *line);
                }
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
            Stmt::Expr { expr, .. }
            | Stmt::Yield { value: expr, .. }
            | Stmt::Defer { expr, .. } => {
                let _ = self.check_expr(expr);
            }
            Stmt::Exit { message, .. } => {
                if let Some(m) = message {
                    let _ = self.check_expr(m);
                }
            }
            Stmt::Skip { .. } | Stmt::Stop { .. } => {}
        }
    }

    fn check_assign(&mut self, target: &Expr, value: &Expr, line: usize) {
        if let Expr::Ident { name, .. } = target
            && let Some(binding) = self.lookup(name).cloned()
            && !binding.is_mut
        {
            let diag = Diagnostic::error(
                "E003",
                self.file,
                line,
                format!("{name} cannot change"),
                format!("You made {name} with let. A let value stays the same."),
                format!("on line {}, write let mut {name}", binding.decl_line),
            )
            .with_patch(
                binding.decl_line,
                format!("let {name}"),
                format!("let mut {name}"),
            );
            self.result.diags.push(diag);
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
            && got != Ty::Unknown
            && *expected != Ty::Unknown
            && got != *expected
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
            Expr::Or { left, action, .. } => self.check_or(left, action),
            Expr::Call { callee, args, .. } => self.check_call(callee, args),
            Expr::Field { value, field, line } => self.check_field(value, field, *line),
            Expr::For { kind, body, .. } => self.check_for(kind, body),
            _ => Ty::Unknown,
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

    fn check_or(&mut self, left: &Expr, action: &OrAction) -> Ty {
        let left_ty = self.check_expr(left);
        if let OrAction::Default(def) = action {
            let _ = self.check_expr(def);
        } else if let OrAction::Exit(Some(msg)) | OrAction::Return(Some(msg)) = action {
            let _ = self.check_expr(msg);
        }
        match left_ty {
            Ty::Result(ok) => *ok,
            other => other,
        }
    }

    fn check_for(&mut self, kind: &ForKind, body: &Block) -> Ty {
        self.push_scope();
        match kind {
            ForKind::Each { pat, iter, .. } => {
                let iter_ty = self.check_expr(iter);
                let elem_ty = match iter_ty {
                    Ty::List(inner) => *inner,
                    _ => Ty::Unknown,
                };
                if let Pattern::Ident(name) = pat {
                    self.bind(name, elem_ty, false, body.line);
                }
            }
            ForKind::While(cond) => {
                let _ = self.check_expr(cond);
            }
            ForKind::Forever => {}
        }
        self.check_block(body);
        self.pop_scope();
        Ty::Void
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
        if let Expr::Ident { name, .. } = callee {
            return match name.as_str() {
                "print" | "assert" => Ty::Void,
                "read" => Ty::Data,
                "len" | "div" | "int" => Ty::Int,
                "float" => Ty::Float,
                other => self
                    .result
                    .functions
                    .get(other)
                    .map_or(Ty::Unknown, |s| s.ret.clone()),
            };
        }
        Ty::Unknown
    }

    fn check_field(&mut self, value: &Expr, field: &str, line: usize) -> Ty {
        let base_ty = self.check_expr(value);
        if let Ty::Record(rec_name) = base_ty
            && let Some(schema) = self.result.records.get(&rec_name)
        {
            if let Some(f) = schema.fields.iter().find(|f| f.name == field) {
                return f.ty.clone();
            }
            self.result.diags.push(Diagnostic::error(
                "E002",
                self.file,
                line,
                format!("record '{rec_name}' has no field '{field}'"),
                "Only declared fields can be read from a record.",
                "Check the field name in the type declaration.",
            ));
        }
        Ty::Unknown
    }

    fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn bind(&mut self, name: &str, ty: Ty, is_mut: bool, decl_line: usize) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name.to_owned(),
                Binding {
                    ty,
                    is_mut,
                    decl_line,
                },
            );
        }
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }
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
