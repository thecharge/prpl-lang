use crate::{CheckResult, FieldInfo, FnSig, RecordSchema, Ty};
use prpl_syntax::ast::{
    BinOp, Block, ElseBranch, Expr, ExternDecl, FnDecl, IsTarget, Item, LimitBound, ListPatItem,
    Pattern, Program, RecPatField, Stmt, StrPart, TypeDecl, TypeExpr,
};
use std::collections::{BTreeMap, BTreeSet};

fn is_extern_list_type(te: &TypeExpr) -> bool {
    match te {
        TypeExpr::List(_) | TypeExpr::Array { .. } => true,
        TypeExpr::Optional(inner)
        | TypeExpr::Limits { base: inner, .. }
        | TypeExpr::Check { base: inner, .. } => is_extern_list_type(inner),
        TypeExpr::Mapped(_)
        | TypeExpr::Literal(_, _)
        | TypeExpr::Indexed { .. }
        | TypeExpr::Named { .. }
        | TypeExpr::Record(_)
        | TypeExpr::Fn { .. }
        | TypeExpr::Union(_)
        | TypeExpr::Intersection(_) => false,
    }
}

impl FieldInfo {
    /// Resolve scalar defaults and optionality for named and inline record validators.
    pub fn from_decl(
        f: &prpl_syntax::ast::RecordFieldDecl,
        ty: Ty,
        min_bound: Option<i64>,
        max_bound: Option<i64>,
    ) -> Self {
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
        Self {
            guard_scalar: f.guard_scalar(),
            optional: f.optional,
            name: f.name.clone(),
            ty,
            min_bound,
            max_bound,
            default_text,
            default_int,
            default_bool: match &f.default {
                Some(Expr::Bool { value, .. }) => Some(*value),
                _ => None,
            },
            default_float_bits: match &f.default {
                Some(Expr::Float { value, .. }) => Some(value.to_bits()),
                _ => None,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Binding {
    pub(crate) ty: Ty,
    pub(crate) is_mut: bool,
    pub(crate) decl_line: usize,
    pub(crate) lambda_depth: usize,
    pub(crate) loop_depth: usize,
}

pub(crate) struct Checker<'a> {
    pub(crate) file: &'a str,
    pub(crate) sources: prpl_syntax::origins::Sources<'a>,
    pub(crate) type_decls: BTreeMap<&'a str, &'a TypeDecl>,
    pub(crate) imports_regex: bool,
    pub(crate) scopes: Vec<BTreeMap<String, Binding>>,
    pub(crate) local_lets: Vec<BTreeMap<String, usize>>,
    pub(crate) current_ret: Option<Ty>,
    pub(crate) loop_depth: usize,
    pub(crate) value_loop_depth: usize,
    pub(crate) in_generator: bool,
    pub(crate) lambda_depth: usize,
    pub(crate) enum_variants: BTreeSet<String>,
    pub(crate) result: CheckResult,
}

impl<'a> Checker<'a> {
    pub(crate) fn new(file: &'a str) -> Self {
        Self {
            file,
            sources: prpl_syntax::origins::Sources::single(file),
            type_decls: BTreeMap::new(),
            imports_regex: false,
            scopes: vec![BTreeMap::new()],
            local_lets: vec![BTreeMap::new()],
            current_ret: None,
            loop_depth: 0,
            value_loop_depth: 0,
            in_generator: false,
            lambda_depth: 0,
            enum_variants: BTreeSet::new(),
            result: CheckResult::default(),
        }
    }

    pub(crate) fn collect_decls(&mut self, program: &'a Program) {
        self.type_decls = prpl_syntax::aliases::declarations(program);
        for (item, file) in self.sources.items(program) {
            self.file = file;
            match item {
                Item::Use { path, line, .. } => {
                    self.imports_regex |= path == "std/regex";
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
                Item::ExternDecl(ex) => self.register_extern(ex),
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
                    Item::ExternDecl(ex) => self.register_extern(ex),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn register_type(&mut self, td: &'a TypeDecl) {
        if let TypeExpr::Record(fields) = &td.ty {
            let mut infos = Vec::new();
            for f in fields {
                let (ty, min_bound, max_bound) = self.resolve_type_with_bounds(&f.ty);
                infos.push(FieldInfo::from_decl(f, ty, min_bound, max_bound));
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

    fn register_extern(&mut self, ex: &ExternDecl) {
        let params = ex
            .params
            .iter()
            .map(|p| {
                if is_extern_list_type(&p.ty) {
                    self.result
                        .diags
                        .push(prpl_diag::checking::extern_list_type(
                            self.file, ex.line, &ex.name,
                        ));
                }
                self.resolve_type(&p.ty)
            })
            .collect();
        let ret = ex.ret.as_ref().map_or(Ty::Void, |r| {
            if is_extern_list_type(&r.ok_ty) {
                self.result
                    .diags
                    .push(prpl_diag::checking::extern_list_type(
                        self.file, ex.line, &ex.name,
                    ));
            }
            self.resolve_type(&r.ok_ty)
        });
        self.result
            .functions
            .insert(ex.name.clone(), FnSig { params, ret });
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
            self.result
                .diags
                .push(prpl_diag::compliance::duplicate_function(
                    self.file, fd.line, &fd.name,
                ));
            return;
        }
        self.result
            .functions
            .insert(fd.name.clone(), FnSig { params, ret });
    }

    pub(crate) fn resolve_type(&self, te: &TypeExpr) -> Ty {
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
            TypeExpr::Named { path, args } => {
                let name = path.last().map_or("", String::as_str);
                self.resolve_named_type(te, name, args)
            }
            _ => (Ty::Unknown, None, None),
        }
    }

    fn resolve_named_type(
        &self,
        te: &TypeExpr,
        name: &str,
        args: &[prpl_syntax::ast::TypeArg],
    ) -> (Ty, Option<i64>, Option<i64>) {
        let ty = match name {
            "int" | "i64" | "i32" | "u64" | "u32" | "usize" => Ty::Int,
            "float" | "f64" | "f32" => Ty::Float,
            "decimal" | "Decimal" => Ty::Decimal,
            "text" => Ty::Text,
            "bool" => Ty::Bool,
            "void" => Ty::Void,
            "list" | "List" => {
                let inner = match args.first() {
                    Some(prpl_syntax::ast::TypeArg::Type(t)) => self.resolve_type(t),
                    _ => Ty::Unknown,
                };
                Ty::List(Box::new(inner))
            }
            other if self.result.records.contains_key(other) => Ty::Record(other.to_owned()),
            _ => {
                let lookup = |name: &str| self.type_decls.get(name).copied();
                if let Some(base) = prpl_syntax::aliases::binding_limits(te, lookup)
                    .or_else(|| prpl_syntax::aliases::scalar_alias(te, lookup))
                {
                    return self.resolve_type_with_bounds(base);
                }
                Ty::Unknown
            }
        };
        (ty, None, None)
    }

    pub(crate) fn bind_pattern(&mut self, pat: &Pattern, ty: Ty, is_mut: bool, line: usize) {
        match pat {
            Pattern::Ident(name) if name != "_" => self.bind(name, ty, is_mut, line),
            Pattern::Ident(_) => {}
            Pattern::Record(fields) => self.bind_record_pattern(fields, &ty, is_mut, line),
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

    fn bind_record_pattern(&mut self, fields: &[RecPatField], ty: &Ty, is_mut: bool, line: usize) {
        let rec_schema = match ty {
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

    pub(crate) fn bind_is_cond(&mut self, cond: &Expr, line: usize) {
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
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
    }

    pub(crate) fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
        self.local_lets.push(BTreeMap::new());
    }

    pub(crate) fn pop_scope(&mut self) {
        self.scopes.pop();
        self.local_lets.pop();
    }

    pub(crate) fn check_unit_test_tier(&mut self, block: &Block, test_name: &str) {
        let mut calls = UnitCalls {
            file: self.file,
            name: test_name,
            functions: &self.result.functions,
            diags: &mut self.result.diags,
        };
        prpl_syntax::walk_block(&mut calls, block);
    }

    pub(crate) fn bind(&mut self, name: &str, ty: Ty, is_mut: bool, decl_line: usize) {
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

    pub(crate) fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }
}

pub(crate) fn types_compatible(got: &Ty, expected: &Ty) -> bool {
    if *got == Ty::Unknown || *expected == Ty::Unknown || got == expected {
        return true;
    }
    match (got, expected) {
        (Ty::List(a), Ty::List(b)) | (Ty::Result(a), Ty::Result(b)) => types_compatible(a, b),
        (a, Ty::Result(b)) => types_compatible(a, b),
        _ => false,
    }
}

pub(crate) use prpl_syntax::ast::block_has_yield;

pub(crate) fn block_always_returns(block: &Block) -> bool {
    block.stmts.iter().any(statement_returns)
}

fn statement_returns(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Return { .. } | Stmt::Exit { .. } => true,
        Stmt::If {
            then_block,
            else_branch: Some(other),
            ..
        } => {
            block_always_returns(then_block)
                && match other {
                    ElseBranch::Block(block) => block_always_returns(block),
                    ElseBranch::ElseIf(next) => statement_returns(next),
                }
        }
        Stmt::Let { .. }
        | Stmt::Assign { .. }
        | Stmt::If {
            else_branch: None, ..
        }
        | Stmt::Yield { .. }
        | Stmt::Defer { .. }
        | Stmt::Skip { .. }
        | Stmt::Stop { .. }
        | Stmt::Expr { .. } => false,
    }
}

pub(crate) fn assign_root_name(target: &Expr) -> Option<&str> {
    let mut cur = target;
    loop {
        match cur {
            Expr::Ident { name, .. } => return Some(name.as_str()),
            Expr::Field { value, .. } => cur = value,
            Expr::Index { value, indices, .. }
                if matches!(indices.as_slice(), [prpl_syntax::ast::IndexItem::Single(_)]) =>
            {
                cur = value;
            }
            _ => return None,
        }
    }
}

pub(crate) fn expr_allocates_heap(expr: &Expr) -> bool {
    match expr {
        Expr::Record { .. } | Expr::List { .. } => true,
        Expr::Str { parts, .. } => parts.iter().any(|p| matches!(p, StrPart::Interp(_))),
        Expr::Int { .. }
        | Expr::WideInt { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Ident { .. }
        | Expr::Unary { .. }
        | Expr::Binary { .. }
        | Expr::Ternary { .. }
        | Expr::Range { .. }
        | Expr::As { .. }
        | Expr::Is { .. }
        | Expr::Or { .. }
        | Expr::Pipe { .. }
        | Expr::Call { .. }
        | Expr::Field { .. }
        | Expr::Index { .. }
        | Expr::Lambda { .. }
        | Expr::For { .. } => false,
    }
}

struct UnitCalls<'a> {
    file: &'a str,
    name: &'a str,
    functions: &'a BTreeMap<String, FnSig>,
    diags: &'a mut Vec<prpl_diag::Diagnostic>,
}

impl prpl_syntax::AstVisitor for UnitCalls<'_> {
    fn visit_expr(&mut self, expr: &Expr) {
        if let Some((op, line)) = crate::test_tiers::denied(expr, self.functions) {
            self.diags
                .push(if op == crate::test_tiers::Restricted::Run {
                    prpl_diag::compliance::e2e_required(self.file, line, self.name)
                } else {
                    prpl_diag::testing::unit_operation(self.file, line, &op.message(self.name))
                });
        }
        prpl_syntax::walk_expr(self, expr);
    }
}
