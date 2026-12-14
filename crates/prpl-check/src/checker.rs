use crate::{CheckResult, FieldInfo, FnSig, RecordSchema, Ty, callee_dotted_name};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    AssignOp, BinOp, Block, ElseBranch, Expr, FnDecl, IsTarget, Item, LimitBound, ListPatItem,
    Pattern, Program, RecPatField, Stmt, StrPart, TypeDecl, TypeExpr,
};
use std::collections::{BTreeMap, BTreeSet};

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
    pub(crate) type_decls: BTreeMap<&'a str, &'a TypeExpr>,
    pub(crate) imports_regex: bool,
    pub(crate) scopes: Vec<BTreeMap<String, Binding>>,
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
            type_decls: BTreeMap::new(),
            imports_regex: false,
            scopes: vec![BTreeMap::new()],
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
        for item in &program.items {
            match item {
                Item::Use { path, line } => {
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

    fn register_type(&mut self, td: &'a TypeDecl) {
        self.type_decls.insert(&td.name, &td.ty);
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
                    guard_scalar: f.guard_scalar(),
                    optional: f.optional,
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
                let ty = match name {
                    "int" | "i64" | "i32" | "u64" | "u32" | "usize" => Ty::Int,
                    "float" | "f64" | "f32" => Ty::Float,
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

    pub(crate) fn bind_pattern(&mut self, pat: &Pattern, ty: Ty, is_mut: bool, line: usize) {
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
            _ => {}
        }
    }

    pub(crate) fn push_scope(&mut self) {
        self.scopes.push(BTreeMap::new());
    }

    pub(crate) fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    pub(crate) fn check_unit_test_tier(&mut self, block: &Block, test_name: &str) {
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

pub(crate) fn block_has_yield(block: &Block) -> bool {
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

pub(crate) fn block_ends_with_is_chain(block: &Block) -> bool {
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

pub(crate) fn block_always_returns(block: &Block) -> bool {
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

pub(crate) fn assign_root_name(target: &Expr) -> Option<&str> {
    let mut cur = target;
    loop {
        match cur {
            Expr::Ident { name, .. } => return Some(name.as_str()),
            Expr::Field { value, .. } | Expr::Index { value, .. } => cur = value,
            _ => return None,
        }
    }
}

pub(crate) fn expr_allocates_heap(expr: &Expr) -> bool {
    match expr {
        Expr::Record { .. } | Expr::List { .. } => true,
        Expr::Str { parts, .. } => parts.iter().any(|p| matches!(p, StrPart::Interp(_))),
        _ => false,
    }
}

/// Map a compound assignment operator to its binary operator (`+=` → `+`).
pub(crate) const fn assign_op_to_binop(op: AssignOp) -> Option<BinOp> {
    match op {
        AssignOp::Set => None,
        AssignOp::Add => Some(BinOp::Add),
        AssignOp::Sub => Some(BinOp::Sub),
        AssignOp::Mul => Some(BinOp::Mul),
        AssignOp::Div => Some(BinOp::Div),
    }
}
