//! Declaration, limit, unit, and recursive-type checks (`T4.1`, `T4.6`, `T4.7`, `T4.9`, `C2`, `C3`).
use super::SoundnessCtx;
use crate::units::UnitDim;
use prpl_syntax::ast::{
    Block, ElseBranch, EnumDecl, Expr, FnDecl, Item, LimitBound, Program, Stmt, TypeArg, TypeDecl,
    TypeExpr,
};
use std::collections::{BTreeMap, BTreeSet};

impl SoundnessCtx<'_> {
    pub(super) fn check_declarations(&mut self, program: &Program) {
        let imported_mods = collect_imported_modules(program);
        self.check_duplicate_type_decls(program);
        self.check_type_exprs_in_program(program, &imported_mods);
        let cyclic_aliases = self.check_alias_cycles(program);
        self.check_type_inhabitability(program, &cyclic_aliases);
        self.check_validator_reentry(program);
    }

    fn check_duplicate_type_decls(&mut self, program: &Program) {
        let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
        for (item, file) in self.sources.items(program) {
            let (name, line) = match unwrap_export(item) {
                Item::TypeDecl(td) => (&td.name, td.line),
                Item::EnumDecl(ed) => (&ed.name, ed.line),
                _ => continue,
            };
            let key = (file.to_owned(), name.clone());
            if let Some(&first) = seen.get(&key) {
                self.diags.push(prpl_diag::soundness::duplicate_type_decl(
                    file, line, name, first,
                ));
            } else {
                seen.insert(key, line);
            }
        }
    }

    fn check_type_exprs_in_program(&mut self, program: &Program, imported_mods: &BTreeSet<String>) {
        let empty = BTreeSet::new();
        for (item, file) in self.sources.items(program) {
            self.file = file;
            match unwrap_export(item) {
                Item::TypeDecl(td) => {
                    let tps: BTreeSet<String> = td.tparams.iter().map(|t| t.name.clone()).collect();
                    self.validate_type_expr(&td.ty, td.line, &tps, imported_mods);
                }
                Item::EnumDecl(ed) => {
                    let tps: BTreeSet<String> = ed.tparams.iter().map(|t| t.name.clone()).collect();
                    for v in &ed.variants {
                        for f in &v.fields {
                            self.validate_type_expr(f, ed.line, &tps, imported_mods);
                        }
                    }
                }
                Item::FnDecl(fd) => self.validate_fn_types(fd, imported_mods),
                Item::Stmt(s) => self.validate_stmt_types(s, &empty, imported_mods),
                Item::TestDecl(td) => self.validate_block_types(&td.body, &empty, imported_mods),
                Item::ProveDecl(pd) => self.validate_block_types(&pd.body, &empty, imported_mods),
                _ => {}
            }
        }
    }

    fn validate_fn_types(&mut self, fd: &FnDecl, imported_mods: &BTreeSet<String>) {
        let tps: BTreeSet<String> = fd.tparams.iter().map(|t| t.name.clone()).collect();
        for p in &fd.params {
            self.validate_type_expr(&p.ty, p.line, &tps, imported_mods);
        }
        if let Some(ret) = &fd.ret {
            self.validate_type_expr(&ret.ok_ty, fd.line, &tps, imported_mods);
            if let Some(err) = &ret.err_ty {
                self.validate_type_expr(err, fd.line, &tps, imported_mods);
            }
        }
        self.validate_block_types(&fd.body, &tps, imported_mods);
    }

    fn validate_block_types(
        &mut self,
        block: &Block,
        tps: &BTreeSet<String>,
        imported_mods: &BTreeSet<String>,
    ) {
        for stmt in &block.stmts {
            self.validate_stmt_types(stmt, tps, imported_mods);
        }
    }

    fn validate_stmt_types(
        &mut self,
        stmt: &Stmt,
        tps: &BTreeSet<String>,
        imported_mods: &BTreeSet<String>,
    ) {
        match stmt {
            Stmt::Let {
                ty, value, line, ..
            } => {
                if let Some(t) = ty {
                    self.validate_type_expr(t, *line, tps, imported_mods);
                }
                self.validate_expr_types(value, tps, imported_mods);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.validate_expr_types(cond, tps, imported_mods);
                self.validate_block_types(then_block, tps, imported_mods);
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => self.validate_block_types(b, tps, imported_mods),
                        ElseBranch::ElseIf(s) => self.validate_stmt_types(s, tps, imported_mods),
                    }
                }
            }
            Stmt::Return { value: Some(e), .. }
            | Stmt::Yield { value: e, .. }
            | Stmt::Expr { expr: e, .. }
            | Stmt::Defer { expr: e, .. } => self.validate_expr_types(e, tps, imported_mods),
            Stmt::Assign { target, value, .. } => {
                self.validate_expr_types(target, tps, imported_mods);
                self.validate_expr_types(value, tps, imported_mods);
            }
            Stmt::Return { value: None, .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }

    fn validate_expr_types(
        &mut self,
        expr: &Expr,
        tps: &BTreeSet<String>,
        imported_mods: &BTreeSet<String>,
    ) {
        match expr {
            Expr::As {
                expr: inner,
                ty,
                line,
                ..
            } => {
                self.validate_expr_types(inner, tps, imported_mods);
                self.validate_type_expr(ty, *line, tps, imported_mods);
            }
            Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
                self.validate_expr_types(left, tps, imported_mods);
                self.validate_expr_types(right, tps, imported_mods);
            }
            Expr::Call { callee, args, .. } => {
                self.validate_expr_types(callee, tps, imported_mods);
                for (_, a) in args {
                    self.validate_expr_types(a, tps, imported_mods);
                }
            }
            Expr::For { body, .. } => self.validate_block_types(body, tps, imported_mods),
            Expr::Or { left, .. } | Expr::Unary { expr: left, .. } => {
                self.validate_expr_types(left, tps, imported_mods);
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
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::Is { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. } => {}
        }
    }

    fn validate_type_expr(
        &mut self,
        te: &TypeExpr,
        line: usize,
        tps: &BTreeSet<String>,
        imported_mods: &BTreeSet<String>,
    ) {
        match te {
            TypeExpr::Limits { base, lo, hi, .. } => {
                self.validate_type_expr(base, line, tps, imported_mods);
                if limits_inverted(lo.as_ref(), hi.as_ref()) {
                    self.diags
                        .push(prpl_diag::soundness::inverted_limits(self.file, line));
                }
            }
            TypeExpr::Named { path, args } => {
                self.validate_named_type(path, args, line, tps, imported_mods);
            }
            TypeExpr::List(i)
            | TypeExpr::Optional(i)
            | TypeExpr::Array { elem: i, .. }
            | TypeExpr::Check { base: i, .. } => {
                self.validate_type_expr(i, line, tps, imported_mods);
            }
            TypeExpr::Union(parts) | TypeExpr::Intersection(parts) => {
                for p in parts {
                    self.validate_type_expr(p, line, tps, imported_mods);
                }
            }
            TypeExpr::Record(fields) | TypeExpr::Indexed { fields, .. } => {
                for f in fields {
                    self.validate_type_expr(&f.ty, line, tps, imported_mods);
                }
                if let TypeExpr::Indexed { index, .. } = te {
                    self.validate_type_expr(&index.value, line, tps, imported_mods);
                }
            }
            TypeExpr::Fn { params, ret } => {
                for p in params {
                    self.validate_type_expr(p, line, tps, imported_mods);
                }
                if let Some(r) = ret {
                    self.validate_type_expr(&r.ok_ty, line, tps, imported_mods);
                    if let Some(e) = &r.err_ty {
                        self.validate_type_expr(e, line, tps, imported_mods);
                    }
                }
            }
            TypeExpr::Mapped(m) => {
                self.validate_type_expr(&m.domain, line, tps, imported_mods);
                self.validate_type_expr(&m.value, line, tps, imported_mods);
            }
            TypeExpr::Literal(..) => {}
        }
    }

    fn validate_named_type(
        &mut self,
        path: &[String],
        args: &[TypeArg],
        line: usize,
        tps: &BTreeSet<String>,
        imported_mods: &BTreeSet<String>,
    ) {
        for arg in args {
            match arg {
                TypeArg::Type(inner) => self.validate_type_expr(inner, line, tps, imported_mods),
                TypeArg::Unit(u) if UnitDim::parse(u).is_err() => {
                    self.diags
                        .push(prpl_diag::soundness::unknown_unit(self.file, line, u));
                }
                _ => {}
            }
        }
        let Some(first) = path.first() else {
            return;
        };
        if path.len() > 1 {
            if self.used_std.contains(first) || imported_mods.contains(first) {
                return;
            }
            if !self.enums.contains_key(first) && !self.records.contains_key(first) {
                self.diags.push(prpl_diag::soundness::unknown_type(
                    self.file,
                    line,
                    &path.join("."),
                ));
            }
            return;
        }
        if !self.is_known_type_name(first, tps, imported_mods) {
            self.diags
                .push(prpl_diag::soundness::unknown_type(self.file, line, first));
        }
    }

    fn is_known_type_name(
        &self,
        name: &str,
        tps: &BTreeSet<String>,
        imported_mods: &BTreeSet<String>,
    ) -> bool {
        tps.contains(name)
            || self.records.contains_key(name)
            || self.enums.contains_key(name)
            || self.declarations.contains_key(name)
            || self.used_std.contains(name)
            || imported_mods.contains(name)
            || is_builtin_type_name(name)
    }

    fn check_alias_cycles(&mut self, program: &Program) -> BTreeSet<String> {
        let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut locations: BTreeMap<String, (&str, usize)> = BTreeMap::new();
        for (item, file) in self.sources.items(program) {
            if let Item::TypeDecl(td) = unwrap_export(item) {
                let mut refs = BTreeSet::new();
                collect_non_consuming_refs(&td.ty, &mut refs);
                edges.insert(td.name.clone(), refs);
                locations.insert(td.name.clone(), (file, td.line));
            }
        }
        let mut cyclic = BTreeSet::new();
        for start in edges.keys() {
            if cyclic.contains(start) {
                continue;
            }
            let mut path = vec![start.as_str()];
            let mut visited = BTreeSet::new();
            if let Some(cycle) = find_cycle_path(start, start, &edges, &mut visited, &mut path) {
                if let Some(&(file, line)) = locations.get(start) {
                    self.diags.push(prpl_diag::soundness::alias_cycle(
                        file,
                        line,
                        &cycle.join(" -> "),
                    ));
                }
                for node in cycle {
                    cyclic.insert(node);
                }
            }
        }
        cyclic
    }

    fn check_type_inhabitability(&mut self, program: &Program, cyclic_aliases: &BTreeSet<String>) {
        let mut type_decls: BTreeMap<String, (&TypeDecl, &str)> = BTreeMap::new();
        let mut enum_decls: BTreeMap<String, (&EnumDecl, &str)> = BTreeMap::new();
        for (item, file) in self.sources.items(program) {
            match unwrap_export(item) {
                Item::TypeDecl(td) => {
                    type_decls.insert(td.name.clone(), (td, file));
                }
                Item::EnumDecl(ed) => {
                    enum_decls.insert(ed.name.clone(), (ed, file));
                }
                _ => {}
            }
        }
        let declared: BTreeSet<&str> = type_decls
            .keys()
            .chain(enum_decls.keys())
            .map(String::as_str)
            .collect();
        let inhabited = compute_inhabited_types(&type_decls, &enum_decls, &declared);
        for (name, (td, file)) in &type_decls {
            if !inhabited.contains(name) && !cyclic_aliases.contains(name) {
                self.diags.push(prpl_diag::soundness::uninhabited_type(
                    file,
                    td.line,
                    name,
                    &format!("{name} -> {name}"),
                ));
            }
        }
        for (name, (ed, file)) in &enum_decls {
            if !inhabited.contains(name) {
                self.diags.push(prpl_diag::soundness::uninhabited_type(
                    file,
                    ed.line,
                    name,
                    &format!("{name} -> {name}"),
                ));
            }
        }
    }

    fn check_validator_reentry(&mut self, program: &Program) {
        let mut aliases: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut fns: BTreeMap<String, &FnDecl> = BTreeMap::new();
        for (item, _) in self.sources.items(program) {
            match unwrap_export(item) {
                Item::TypeDecl(td) => {
                    let mut refs = BTreeSet::new();
                    collect_non_consuming_refs(&td.ty, &mut refs);
                    aliases.insert(td.name.clone(), refs);
                }
                Item::FnDecl(fd) => {
                    fns.insert(fd.name.clone(), fd);
                }
                _ => {}
            }
        }
        for (item, file) in self.sources.items(program) {
            if let Item::TypeDecl(td) = unwrap_export(item) {
                let mut visited_fns = BTreeSet::new();
                if check_ty_reenters(&td.ty, &td.name, &aliases, &fns, &mut visited_fns) {
                    self.diags.push(prpl_diag::soundness::alias_cycle(
                        file,
                        td.line,
                        &format!("{} -> {}", td.name, td.name),
                    ));
                }
            }
        }
    }
}

fn check_ty_reenters(
    ty: &TypeExpr,
    target: &str,
    aliases: &BTreeMap<String, BTreeSet<String>>,
    fns: &BTreeMap<String, &FnDecl>,
    visited_fns: &mut BTreeSet<String>,
) -> bool {
    match ty {
        TypeExpr::Check {
            base, param, cond, ..
        } => {
            expr_reenters_validator(cond, param, target, aliases, fns, visited_fns)
                || check_ty_reenters(base, target, aliases, fns, visited_fns)
        }
        TypeExpr::Limits { base, .. } | TypeExpr::Optional(base) => {
            check_ty_reenters(base, target, aliases, fns, visited_fns)
        }
        TypeExpr::Mapped(_)
        | TypeExpr::Literal(_, _)
        | TypeExpr::Indexed { .. }
        | TypeExpr::Named { .. }
        | TypeExpr::Record(_)
        | TypeExpr::Fn { .. }
        | TypeExpr::List(_)
        | TypeExpr::Array { .. }
        | TypeExpr::Union(_)
        | TypeExpr::Intersection(_) => false,
    }
}

fn type_reaches(
    name: &str,
    target: &str,
    aliases: &BTreeMap<String, BTreeSet<String>>,
    seen: &mut BTreeSet<String>,
) -> bool {
    if name == target {
        return true;
    }
    if !seen.insert(name.to_owned()) {
        return false;
    }
    aliases
        .get(name)
        .is_some_and(|nexts| nexts.iter().any(|n| type_reaches(n, target, aliases, seen)))
}

fn expr_reenters_validator(
    expr: &Expr,
    param: &str,
    target: &str,
    aliases: &BTreeMap<String, BTreeSet<String>>,
    fns: &BTreeMap<String, &FnDecl>,
    visited_fns: &mut BTreeSet<String>,
) -> bool {
    match expr {
        Expr::As {
            expr: inner, ty, ..
        } => {
            (is_same_param(inner, param) && type_expr_reaches_target(ty, target, aliases))
                || expr_reenters_validator(inner, param, target, aliases, fns, visited_fns)
        }
        Expr::Is {
            expr: inner,
            target: prpl_syntax::ast::IsTarget::Named { path, .. },
            ..
        } => {
            (is_same_param(inner, param)
                && path
                    .last()
                    .is_some_and(|n| type_reaches(n, target, aliases, &mut BTreeSet::new())))
                || expr_reenters_validator(inner, param, target, aliases, fns, visited_fns)
        }
        Expr::Call { callee, args, .. } => {
            call_reenters_validator(callee, args, param, target, aliases, fns, visited_fns)
        }
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            expr_reenters_validator(left, param, target, aliases, fns, visited_fns)
                || expr_reenters_validator(right, param, target, aliases, fns, visited_fns)
        }
        Expr::Unary { expr: inner, .. } | Expr::Or { left: inner, .. } => {
            expr_reenters_validator(inner, param, target, aliases, fns, visited_fns)
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            expr_reenters_validator(cond, param, target, aliases, fns, visited_fns)
                || expr_reenters_validator(then_expr, param, target, aliases, fns, visited_fns)
                || expr_reenters_validator(else_expr, param, target, aliases, fns, visited_fns)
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
        | Expr::Range { .. }
        | Expr::Is { .. }
        | Expr::Field { .. }
        | Expr::Index { .. }
        | Expr::Lambda { .. }
        | Expr::For { .. } => false,
    }
}

fn call_reenters_validator(
    callee: &Expr,
    args: &[(bool, Expr)],
    param: &str,
    target: &str,
    aliases: &BTreeMap<String, BTreeSet<String>>,
    fns: &BTreeMap<String, &FnDecl>,
    visited_fns: &mut BTreeSet<String>,
) -> bool {
    if let Expr::Ident { name: fname, .. } = callee
        && let Some(fd) = fns.get(fname)
        && visited_fns.insert(fname.clone())
    {
        for (i, (_, arg)) in args.iter().enumerate() {
            if matches!(arg, Expr::Ident { name, .. } if name == param)
                && let Some(p) = fd.params.get(i)
                && let prpl_syntax::ast::Pattern::Ident(pname) = &p.pat
                && block_reenters_validator(&fd.body, pname, target, aliases, fns, visited_fns)
            {
                return true;
            }
        }
    }
    args.iter()
        .any(|(_, a)| expr_reenters_validator(a, param, target, aliases, fns, visited_fns))
}

fn block_reenters_validator(
    block: &Block,
    param: &str,
    target: &str,
    aliases: &BTreeMap<String, BTreeSet<String>>,
    fns: &BTreeMap<String, &FnDecl>,
    visited_fns: &mut BTreeSet<String>,
) -> bool {
    for stmt in &block.stmts {
        let hit = match stmt {
            Stmt::Return { value: Some(e), .. }
            | Stmt::Let { value: e, .. }
            | Stmt::Expr { expr: e, .. } => {
                expr_reenters_validator(e, param, target, aliases, fns, visited_fns)
            }
            Stmt::If {
                cond, then_block, ..
            } => {
                expr_reenters_validator(cond, param, target, aliases, fns, visited_fns)
                    || block_reenters_validator(
                        then_block,
                        param,
                        target,
                        aliases,
                        fns,
                        visited_fns,
                    )
            }
            Stmt::Assign { .. }
            | Stmt::Return { value: None, .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => false,
        };
        if hit {
            return true;
        }
    }
    false
}

fn is_same_param(expr: &Expr, param: &str) -> bool {
    matches!(expr, Expr::Ident { name, .. } if name == param)
}

fn type_expr_reaches_target(
    ty: &TypeExpr,
    target: &str,
    aliases: &BTreeMap<String, BTreeSet<String>>,
) -> bool {
    let mut refs = BTreeSet::new();
    collect_non_consuming_refs(ty, &mut refs);
    refs.iter()
        .any(|n| type_reaches(n, target, aliases, &mut BTreeSet::new()))
}

fn compute_inhabited_types(
    type_decls: &BTreeMap<String, (&TypeDecl, &str)>,
    enum_decls: &BTreeMap<String, (&EnumDecl, &str)>,
    declared: &BTreeSet<&str>,
) -> BTreeSet<String> {
    let mut inhabited = BTreeSet::new();
    loop {
        let before = inhabited.len();
        for (name, (td, _)) in type_decls {
            if !inhabited.contains(name) && type_expr_inhabited(&td.ty, declared, &inhabited) {
                inhabited.insert(name.clone());
            }
        }
        for (name, (ed, _)) in enum_decls {
            if !inhabited.contains(name)
                && ed.variants.iter().any(|v| {
                    v.fields
                        .iter()
                        .all(|f| type_expr_inhabited(f, declared, &inhabited))
                })
            {
                inhabited.insert(name.clone());
            }
        }
        if inhabited.len() == before {
            return inhabited;
        }
    }
}

fn unwrap_export(item: &Item) -> &Item {
    match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    }
}

fn collect_imported_modules(program: &Program) -> BTreeSet<String> {
    let mut mods = BTreeSet::new();
    for item in &program.items {
        if let Item::Use { path, alias, .. } = item {
            mods.insert(prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned());
        }
    }
    mods
}

#[allow(clippy::cast_precision_loss)]
fn limits_inverted(lo: Option<&LimitBound>, hi: Option<&LimitBound>) -> bool {
    match (lo, hi) {
        (Some(LimitBound::Int(a)), Some(LimitBound::Int(b))) => a > b,
        (Some(LimitBound::Float(a)), Some(LimitBound::Float(b))) => a > b,
        (Some(LimitBound::Int(a)), Some(LimitBound::Float(b))) => (*a as f64) > *b,
        (Some(LimitBound::Float(a)), Some(LimitBound::Int(b))) => *a > (*b as f64),
        _ => false,
    }
}

fn collect_non_consuming_refs(ty: &TypeExpr, out: &mut BTreeSet<String>) {
    match ty {
        TypeExpr::Named { path, .. } => {
            if let Some(last) = path.last() {
                out.insert(last.clone());
            }
        }
        TypeExpr::Optional(inner)
        | TypeExpr::Limits { base: inner, .. }
        | TypeExpr::Check { base: inner, .. } => collect_non_consuming_refs(inner, out),
        TypeExpr::Union(parts) | TypeExpr::Intersection(parts) => {
            for p in parts {
                collect_non_consuming_refs(p, out);
            }
        }
        TypeExpr::Mapped(_)
        | TypeExpr::Literal(_, _)
        | TypeExpr::Indexed { .. }
        | TypeExpr::Record(_)
        | TypeExpr::Fn { .. }
        | TypeExpr::List(_)
        | TypeExpr::Array { .. } => {}
    }
}

fn find_cycle_path<'a>(
    target: &str,
    cur: &'a str,
    edges: &'a BTreeMap<String, BTreeSet<String>>,
    visited: &mut BTreeSet<&'a str>,
    path: &mut Vec<&'a str>,
) -> Option<Vec<String>> {
    let nexts = edges.get(cur)?;
    for next in nexts {
        if next == target {
            let mut result: Vec<String> = path.iter().map(|s| (*s).to_owned()).collect();
            result.push(target.to_owned());
            return Some(result);
        }
        if edges.contains_key(next) && visited.insert(next.as_str()) {
            path.push(next.as_str());
            if let Some(found) = find_cycle_path(target, next, edges, visited, path) {
                return Some(found);
            }
            path.pop();
        }
    }
    None
}

fn type_expr_inhabited(
    ty: &TypeExpr,
    declared: &BTreeSet<&str>,
    inhabited: &BTreeSet<String>,
) -> bool {
    match ty {
        TypeExpr::Optional(_)
        | TypeExpr::List(_)
        | TypeExpr::Literal(..)
        | TypeExpr::Fn { .. }
        | TypeExpr::Mapped(_) => true,
        TypeExpr::Array { elem, dims } => {
            dims.iter()
                .any(|d| matches!(d, prpl_syntax::ast::ArrayDim::Fixed(0)))
                || type_expr_inhabited(elem, declared, inhabited)
        }
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => {
            type_expr_inhabited(base, declared, inhabited)
        }
        TypeExpr::Union(parts) => parts
            .iter()
            .any(|p| type_expr_inhabited(p, declared, inhabited)),
        TypeExpr::Intersection(parts) => parts
            .iter()
            .all(|p| type_expr_inhabited(p, declared, inhabited)),
        TypeExpr::Record(fields) | TypeExpr::Indexed { fields, .. } => fields
            .iter()
            .filter(|f| !f.optional && f.default.is_none())
            .all(|f| type_expr_inhabited(&f.ty, declared, inhabited)),
        TypeExpr::Named { path, .. } => {
            let name = path.last().map_or("", String::as_str);
            !declared.contains(name) || inhabited.contains(name)
        }
    }
}

#[allow(clippy::too_many_lines)]
fn is_builtin_type_name(name: &str) -> bool {
    use prpl_constants::types;
    matches!(
        name,
        types::INT
            | types::FLOAT
            | types::TEXT
            | types::BOOL
            | types::VOID
            | types::NULL
            | types::DATA
            | types::RECORD
            | types::CHAR
            | types::I8
            | types::I16
            | types::I32
            | types::I64
            | types::I128
            | types::I256
            | types::I512
            | types::U8
            | types::U16
            | types::U32
            | types::U64
            | types::U128
            | types::U256
            | types::U512
            | types::USIZE
            | types::ISIZE
            | types::F16
            | types::BF16
            | types::F32
            | types::F64
            | types::F128
            | types::EMAIL
            | types::E164
            | types::COUNTRY_CODE
            | types::LANGUAGE_TAG
            | types::CURRENCY
            | types::IBAN
            | types::BIC
            | types::UUID
            | types::ULID
            | types::URL
            | types::IP_ADDR
            | types::CIDR
            | types::MAC_ADDR
            | types::HOSTNAME
            | types::SEMVER
            | types::MIME_TYPE
            | "any"
            | "never"
            | "byte"
            | "decimal"
            | "Decimal"
            | "int256"
            | "uint256"
            | "list"
            | "Map"
            | "Set"
            | "Ring"
            | "Board"
            | "Buf"
            | "File"
            | "Socket"
            | "Stream"
            | "Handle"
            | "Record"
            | "Error"
            | "Fault"
            | "uint64"
            | "IoError"
            | "ValidationError"
            | "ParseError"
            | "NetError"
            | "NodeError"
            | "MemoryError"
            | "TimeoutError"
            | "AuthError"
            | "DbError"
            | "JsonError"
            | "RegexError"
            | "TimeError"
            | "MathError"
            | "GpuError"
            | "BpeError"
            | "HttpError"
            | "NotFound"
            | "Date"
            | "Time"
            | "DateTime"
            | "Instant"
            | "Duration"
            | "Zone"
            | "Country"
            | "Frame"
            | "Series"
            | "Array"
            | "Tensor"
            | "Request"
            | "Response"
            | "Router"
            | "Client"
            | "Server"
            | "Figure"
            | "Axes"
            | "Canvas"
            | "Tokenizer"
            | "Model"
            | "Buffer"
            | "Device"
            | "Group"
            | "Queue"
            | "Pool"
            | "Regex"
            | "Match"
            | "Span"
            | "Trace"
            | "Agent"
            | "Session"
            | "Process"
    )
}
