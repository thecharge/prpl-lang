//! Exhaustive AST→PIR lowering for all Level 1–3 expressions, statements,
//! `T or E`, `if ... is`, closures, generators, `cap` loops, `mem.limit`,
//! pipelines, destructuring, and `std/*` calls (`Task 6.2`).

use crate::{
    PirBuildMeta, PirExpr, PirExternFn, PirFieldCheck, PirFn, PirIndexItem, PirIsTarget,
    PirListPatItem, PirModule, PirOrAction, PirPattern, PirPrintPart, PirProve, PirRecPatField,
    PirRecordField, PirStmt, PirTest, PirTypeCheck,
};
use prpl_check::{CheckResult, Ty, WaitKind};
use prpl_syntax::ast::{
    BinOp, Block, CapSpec, ElseBranch, Expr, ExternDecl, FnDecl, ForKind, IndexItem, IsTarget,
    Item, LambdaBody, LimitBound, ListPatItem, OrAction, Pattern, Program, ProveDecl, RecPatField,
    RecordFieldInit, Stmt, StrPart, TypeArg, TypeExpr, UnaryOp,
};
use std::collections::{BTreeMap, BTreeSet};

/// Lower a checked AST [`Program`] into a complete typed [`PirModule`].
pub fn lower_program(program: &Program, checked: &CheckResult) -> PirModule {
    let mut ctx = LowerCtx {
        checked,
        vars: BTreeMap::new(),
        seen_fn_names: BTreeMap::new(),
    };
    let mut imports = Vec::new();
    let mut enums = BTreeMap::new();
    let mut functions = Vec::new();
    let mut externs = Vec::new();
    let mut main_stmts = Vec::new();
    let mut tests = Vec::new();
    let mut proves = Vec::new();
    let mut packed_records = BTreeSet::new();
    let mut record_aligns = BTreeMap::new();
    let mut record_field_c_types = BTreeMap::new();
    let mut record_field_arrays = BTreeMap::new();
    let mut type_checks = BTreeMap::new();

    for item in &program.items {
        let (outer_decs, inner) = match item {
            Item::Export {
                decorators, item, ..
            } => (decorators.as_slice(), item.as_ref()),
            other => (&[][..], other),
        };
        match inner {
            Item::Use { path, .. } => {
                let effective = path.rsplit('/').next().unwrap_or(path).to_owned();
                imports.push((path.clone(), effective));
            }
            Item::TypeDecl(td) => {
                collect_type_meta(
                    td,
                    &mut packed_records,
                    &mut record_aligns,
                    &mut record_field_c_types,
                    &mut record_field_arrays,
                );
                if let Some(tc) = ctx.lower_type_check(td) {
                    type_checks.insert(td.name.clone(), tc);
                }
            }
            Item::EnumDecl(ed) => {
                let variants = ed.variants.iter().map(|v| v.name.clone()).collect();
                enums.insert(ed.name.clone(), variants);
            }
            Item::ExternDecl(ex) => externs.push(lower_extern(ex)),
            Item::FnDecl(fd) => functions.push(ctx.lower_fn(fd, outer_decs)),
            Item::TestDecl(td) => tests.push(ctx.lower_test(td)),
            Item::ProveDecl(pd) => proves.push(ctx.lower_prove(pd)),
            Item::Stmt(stmt) => main_stmts.push(ctx.lower_stmt(stmt)),
            Item::Export { .. } => {}
        }
    }

    PirModule {
        records: checked.records.clone(),
        record_field_c_types,
        record_field_arrays,
        type_checks,
        enums,
        packed_records,
        record_aligns,
        imports,
        externs,
        functions,
        main_stmts,
        tests,
        proves,
        build_meta: PirBuildMeta::default(),
    }
}

fn collect_type_meta(
    td: &prpl_syntax::ast::TypeDecl,
    packed_records: &mut BTreeSet<String>,
    record_aligns: &mut BTreeMap<String, usize>,
    record_field_c_types: &mut BTreeMap<(String, String), String>,
    record_field_arrays: &mut BTreeMap<(String, String), (String, usize)>,
) {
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
    if let TypeExpr::Record(fields) = &td.ty {
        for f in fields {
            if let Some(cty) = type_expr_c_scalar(&f.ty) {
                record_field_c_types.insert((td.name.clone(), f.name.clone()), cty.to_owned());
            } else if let TypeExpr::Array { elem, dims } = &f.ty
                && let Some(prpl_syntax::ast::ArrayDim::Fixed(len)) = dims.first()
            {
                let elem_name = match elem.as_ref() {
                    TypeExpr::Named { path, .. } => {
                        path.last().cloned().unwrap_or_else(|| "int".to_owned())
                    }
                    _ => "int".to_owned(),
                };
                record_field_arrays.insert((td.name.clone(), f.name.clone()), (elem_name, *len));
            }
        }
    }
}

fn type_expr_c_scalar(ty: &TypeExpr) -> Option<&'static str> {
    match ty {
        TypeExpr::Named { path, .. } => match path.last().map(String::as_str)? {
            "u8" => Some("uint8_t"),
            "i8" => Some("int8_t"),
            "u16" => Some("uint16_t"),
            "i16" => Some("int16_t"),
            "u32" => Some("uint32_t"),
            "i32" => Some("int32_t"),
            "u64" => Some("uint64_t"),
            "i64" | "int" => Some("int64_t"),
            "usize" => Some("size_t"),
            "isize" => Some("intptr_t"),
            "f32" => Some("float"),
            "f64" | "float" => Some("double"),
            "bool" => Some("bool"),
            "text" => Some("const char *"),
            _ => None,
        },
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => type_expr_c_scalar(base),
        _ => None,
    }
}

fn lower_extern(ex: &ExternDecl) -> PirExternFn {
    let params = ex
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let name = pattern_primary_name(&p.pat).unwrap_or_else(|| format!("arg{i}"));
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

fn scale_int_unit(value: i64, unit: Option<&str>) -> i64 {
    if let Some(u) = unit
        && let Some(mult) = prpl_stdlib::parse_mem_unit_multiplier(u)
        && let Ok(m_i64) = i64::try_from(mult)
    {
        return value.saturating_mul(m_i64);
    }
    value
}

fn type_expr_to_ty(ty: &TypeExpr) -> Ty {
    match ty {
        TypeExpr::Named { path, .. } => match path.last().map(String::as_str) {
            Some(
                "int" | "i8" | "i16" | "i32" | "i64" | "isize" | "u8" | "u16" | "u32" | "u64"
                | "usize",
            ) => Ty::Int,
            Some("float" | "f16" | "bf16" | "f32" | "f64") => Ty::Float,
            Some("bool") => Ty::Bool,
            Some("text") => Ty::Text,
            Some("void") => Ty::Void,
            Some("Data") => Ty::Data,
            Some(other) => Ty::Record(other.to_owned()),
            None => Ty::Unknown,
        },
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => type_expr_to_ty(base),
        TypeExpr::List(elem) | TypeExpr::Array { elem, .. } => {
            Ty::List(Box::new(type_expr_to_ty(elem)))
        }
        TypeExpr::Optional(inner) => type_expr_to_ty(inner),
        TypeExpr::Record(_)
        | TypeExpr::Union(_)
        | TypeExpr::Intersection(_)
        | TypeExpr::Fn { .. } => Ty::Unknown,
    }
}

fn type_expr_name(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Named { path, .. } => path.join("."),
        TypeExpr::List(inner) | TypeExpr::Array { elem: inner, .. } => {
            format!("{}[]", type_expr_name(inner))
        }
        TypeExpr::Optional(inner) => format!("{}?", type_expr_name(inner)),
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => type_expr_name(base),
        TypeExpr::Record(_) => "record".to_owned(),
        TypeExpr::Union(items) => items
            .iter()
            .map(type_expr_name)
            .collect::<Vec<_>>()
            .join(" | "),
        TypeExpr::Intersection(items) => items
            .iter()
            .map(type_expr_name)
            .collect::<Vec<_>>()
            .join(" & "),
        TypeExpr::Fn { .. } => "fn".to_owned(),
    }
}

fn collect_pattern_names(pat: &Pattern, out: &mut Vec<String>) {
    match pat {
        Pattern::Ident(n) if n != "_" => out.push(n.clone()),
        Pattern::Ident(_) => {}
        Pattern::List(items) => {
            for item in items {
                match item {
                    ListPatItem::Rest(name) if name != "_" => out.push(name.clone()),
                    ListPatItem::Rest(_) => {}
                    ListPatItem::Item { pat, .. } => collect_pattern_names(pat, out),
                }
            }
        }
        Pattern::Record(fields) => {
            for field in fields {
                match field {
                    RecPatField::Rest(name) if name != "_" => out.push(name.clone()),
                    RecPatField::Rest(_) => {}
                    RecPatField::Field { pat, .. } => collect_pattern_names(pat, out),
                }
            }
        }
    }
}

fn pattern_primary_name(pat: &Pattern) -> Option<String> {
    match pat {
        Pattern::Ident(n) => Some(n.clone()),
        _ => None,
    }
}

struct LowerCtx<'a> {
    checked: &'a CheckResult,
    vars: BTreeMap<String, Ty>,
    seen_fn_names: BTreeMap<String, usize>,
}

impl LowerCtx<'_> {
    fn unique_fn_name(&mut self, base: &str) -> String {
        let count = self.seen_fn_names.entry(base.to_owned()).or_insert(0);
        let name = if *count == 0 {
            base.to_owned()
        } else {
            format!("{base}$overload{}", *count)
        };
        *count += 1;
        name
    }

    fn lower_fn(&mut self, fd: &FnDecl, outer_decs: &[prpl_syntax::ast::Decorator]) -> PirFn {
        let saved = self.vars.clone();
        let sig = self.checked.functions.get(&fd.name);
        let mut params = Vec::new();
        let mut param_defaults = Vec::new();
        let mut mut_params = Vec::new();
        let has_rest_param = fd.params.last().is_some_and(|p| p.is_rest);
        for (idx, p) in fd.params.iter().enumerate() {
            let explicit_ty = type_expr_to_ty(&p.ty);
            let ty = if explicit_ty == Ty::Unknown {
                sig.and_then(|s| s.params.get(idx))
                    .cloned()
                    .unwrap_or(Ty::Unknown)
            } else {
                explicit_ty
            };
            if let Pattern::Ident(name) = &p.pat {
                self.vars.insert(name.clone(), ty.clone());
                params.push((name.clone(), ty));
            } else {
                let mut names = Vec::new();
                collect_pattern_names(&p.pat, &mut names);
                for n in &names {
                    self.vars.insert(n.clone(), Ty::Unknown);
                }
                params.push((format!("__pat{idx}"), ty));
            }
            param_defaults.push(p.default.as_ref().map(|d| self.lower_expr(d).0));
            mut_params.push(p.is_mut);
        }
        let ret = sig.map_or_else(
            || {
                fd.ret
                    .as_ref()
                    .map_or(Ty::Void, |r| type_expr_to_ty(&r.ok_ty))
            },
            |s| s.ret.clone(),
        );
        let is_generator = fd.ret.as_ref().is_some_and(|r| r.is_yield);
        let mut combined_decs = outer_decs.to_vec();
        combined_decs.extend(fd.decorators.iter().cloned());
        let (is_isolated, is_gpu, is_checkpoint, is_decorator, stage_name, span_name, decorators) =
            extract_fn_decorators(&combined_decs, &fd.name);
        let body = self.lower_block(&fd.body);
        let wait_kind = if is_generator || body_may_wait(&body) {
            WaitKind::MayWait
        } else {
            WaitKind::Sync
        };
        self.vars = saved;
        PirFn {
            name: self.unique_fn_name(&fd.name),
            params,
            param_defaults,
            has_rest_param,
            mut_params,
            ret,
            wait_kind,
            is_generator,
            is_isolated,
            is_gpu,
            is_checkpoint,
            stage_name,
            span_name,
            decorators,
            is_decorator,
            body,
        }
    }

    fn lower_type_check(&mut self, td: &prpl_syntax::ast::TypeDecl) -> Option<PirTypeCheck> {
        let type_params: Vec<String> = td.tparams.iter().map(|tp| tp.name.clone()).collect();
        let mut check = None;
        let mut inner = &td.ty;
        if let TypeExpr::Check {
            base,
            param,
            cond,
            message,
        } = inner
        {
            let saved = self.vars.clone();
            self.vars.insert(param.clone(), Ty::Unknown);
            for tp in &type_params {
                self.vars.insert(tp.clone(), Ty::Text);
            }
            let (cond_pir, _) = self.lower_expr(cond);
            self.vars = saved;
            check = Some((param.clone(), Box::new(cond_pir), message.clone()));
            inner = base;
        }
        let limits = extract_type_limits(inner);
        let core = match inner {
            TypeExpr::Limits { base, .. } => base.as_ref(),
            other => other,
        };
        let mut fields = Vec::new();
        let base = if let TypeExpr::Record(rfields) = core {
            for f in rfields {
                let flim = extract_type_limits(&f.ty);
                let fbase = type_expr_name(&f.ty);
                fields.push(PirFieldCheck {
                    name: f.name.clone(),
                    base: fbase,
                    limits: flim,
                });
            }
            "record".to_owned()
        } else {
            type_expr_name(core)
        };
        if base == "record"
            || check.is_some()
            || limits.is_some()
            || fields.iter().any(|f| f.limits.is_some())
        {
            Some(PirTypeCheck {
                base,
                type_params,
                limits,
                fields,
                check,
            })
        } else {
            None
        }
    }

    fn lower_test(&mut self, td: &prpl_syntax::ast::TestDecl) -> PirTest {
        let doc_path = td.decorators.iter().find_map(|d| {
            if d.name == "doc" {
                d.args.first().and_then(extract_plain_str)
            } else {
                None
            }
        });
        let saved = self.vars.clone();
        let mut for_each_wrap = None;
        if let Some((pat, iter_expr)) = &td.for_each {
            let (iter_pir, iter_ty) = self.lower_expr(iter_expr);
            let elem_ty = match iter_ty {
                Ty::List(e) => *e,
                _ => Ty::Unknown,
            };
            let mut names = Vec::new();
            collect_pattern_names(pat, &mut names);
            for n in &names {
                self.vars.insert(n.clone(), elem_ty.clone());
            }
            for_each_wrap = Some((names, iter_pir));
        }
        let raw_body = self.lower_block(&td.body);
        self.vars = saved;
        let body = if let Some((pat_names, iter)) = for_each_wrap {
            vec![PirStmt::ForEach {
                pat_names,
                iter,
                cap: None,
                body: raw_body,
            }]
        } else {
            raw_body
        };
        PirTest {
            name: td.name.clone(),
            doc_path,
            doc: td.doc.clone(),
            span: td.span,
            body,
        }
    }

    fn lower_prove(&mut self, pd: &ProveDecl) -> PirProve {
        let bound = pd.decorators.iter().find_map(|d| {
            if d.name == "bound"
                && let Some(Expr::Int { value, .. }) = d.args.first()
            {
                usize::try_from(*value).ok()
            } else {
                None
            }
        });
        let saved = self.vars.clone();
        let body = self.lower_block(&pd.body);
        self.vars = saved;
        PirProve {
            name: pd.name.clone(),
            bound,
            body,
        }
    }

    fn lower_block(&mut self, block: &Block) -> Vec<PirStmt> {
        block.stmts.iter().map(|s| self.lower_stmt(s)).collect()
    }

    fn lower_stmt(&mut self, stmt: &Stmt) -> PirStmt {
        match stmt {
            Stmt::Let { pat, ty, value, .. } => self.lower_let(pat, ty.as_ref(), value),
            Stmt::Assign {
                target, op, value, ..
            } => {
                let (val, _) = self.lower_expr(value);
                if let Expr::Ident { name, .. } = target {
                    PirStmt::Assign {
                        name: name.clone(),
                        op: *op,
                        value: val,
                    }
                } else {
                    let (tgt, _) = self.lower_expr(target);
                    PirStmt::AssignTarget {
                        target: tgt,
                        op: *op,
                        value: val,
                    }
                }
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => self.lower_if(cond, then_block, else_branch.as_ref()),
            Stmt::Return { value, .. } => {
                PirStmt::Return(value.as_ref().map(|e| self.lower_expr(e).0))
            }
            Stmt::Defer { expr, .. } => PirStmt::Defer(self.lower_expr(expr).0),
            Stmt::Yield { value, .. } => PirStmt::Yield(self.lower_expr(value).0),
            Stmt::Skip { .. } => PirStmt::Skip,
            Stmt::Stop { .. } => PirStmt::Stop,
            Stmt::Exit { message, .. } => {
                PirStmt::Exit(message.as_ref().and_then(extract_plain_str))
            }
            Stmt::Expr { expr, line } => self.lower_expr_stmt(expr, *line),
        }
    }

    fn lower_let(&mut self, pat: &Pattern, ann: Option<&TypeExpr>, value: &Expr) -> PirStmt {
        if let Pattern::Ident(name) = pat {
            if let Some(csv) = self.try_lower_csv_load(name, value) {
                return csv;
            }
            let (mut expr, inferred) = self.lower_expr(value);
            if let Some(TypeExpr::Limits { lo, hi, .. }) = ann {
                expr = PirExpr::CheckRange {
                    expr: Box::new(expr),
                    lo: lo.as_ref().and_then(limit_bound_f64),
                    hi: hi.as_ref().and_then(limit_bound_f64),
                    line: 0,
                };
            }
            let ty = ann.map_or(inferred, type_expr_to_ty);
            self.vars.insert(name.clone(), ty.clone());
            return PirStmt::Let {
                name: name.clone(),
                ty,
                value: expr,
            };
        }
        let (expr, inferred) = self.lower_expr(value);
        let ty = ann.map_or(inferred, type_expr_to_ty);
        let mut names = Vec::new();
        collect_pattern_names(pat, &mut names);
        for n in &names {
            self.vars.insert(n.clone(), Ty::Unknown);
        }
        let lowered_pat = self.lower_pattern(pat);
        PirStmt::LetPattern {
            names,
            pattern: lowered_pat,
            ty,
            value: expr,
        }
    }

    fn lower_pattern(&mut self, pat: &Pattern) -> PirPattern {
        match pat {
            Pattern::Ident(n) => PirPattern::Ident(n.clone()),
            Pattern::List(items) => PirPattern::List(
                items
                    .iter()
                    .map(|it| match it {
                        ListPatItem::Rest(n) => PirListPatItem::Rest(n.clone()),
                        ListPatItem::Item { pat, default } => PirListPatItem::Item {
                            pat: self.lower_pattern(pat),
                            default: default.as_ref().map(|d| self.lower_expr(d).0),
                        },
                    })
                    .collect(),
            ),
            Pattern::Record(fields) => PirPattern::Record(
                fields
                    .iter()
                    .map(|f| match f {
                        RecPatField::Rest(n) => PirRecPatField::Rest(n.clone()),
                        RecPatField::Field { name, pat, default } => PirRecPatField::Field {
                            name: name.clone(),
                            pat: self.lower_pattern(pat),
                            default: default.as_ref().map(|d| self.lower_expr(d).0),
                        },
                    })
                    .collect(),
            ),
        }
    }

    fn lower_if(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
    ) -> PirStmt {
        let (cond_e, _) = self.lower_expr(cond);
        let saved = self.vars.clone();
        if let Expr::Is {
            target: IsTarget::Named { bindings, .. },
            ..
        } = cond
        {
            let mut names = Vec::new();
            for pat in bindings {
                collect_pattern_names(pat, &mut names);
            }
            for n in names {
                self.vars.insert(n, Ty::Unknown);
            }
        }
        let then_body = self.lower_block(then_block);
        self.vars = saved;
        let else_body = match else_branch {
            Some(ElseBranch::Block(b)) => self.lower_block(b),
            Some(ElseBranch::ElseIf(inner)) => vec![self.lower_stmt(inner)],
            None => Vec::new(),
        };
        PirStmt::If {
            cond: cond_e,
            then_body,
            else_body,
        }
    }

    fn try_lower_csv_load(&mut self, var_name: &str, expr: &Expr) -> Option<PirStmt> {
        let Expr::Or { left, action, .. } = expr else {
            return None;
        };
        let Expr::As {
            expr: read_expr,
            ty: TypeExpr::List(elem_ty),
            ..
        } = left.as_ref()
        else {
            return None;
        };
        let TypeExpr::Named { path: ty_path, .. } = elem_ty.as_ref() else {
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

    fn lower_expr_stmt(&mut self, expr: &Expr, line: usize) -> PirStmt {
        match expr {
            Expr::Call { callee, args, .. } => {
                if let Expr::Ident { name, .. } = callee.as_ref() {
                    if name == "print" {
                        return PirStmt::Print(self.lower_print_args(args));
                    }
                    if name == "assert" {
                        let cond = args
                            .first()
                            .map_or(PirExpr::Bool(false), |(_, e)| self.lower_expr(e).0);
                        let message = args
                            .get(1)
                            .and_then(|(_, e)| extract_plain_str(e))
                            .unwrap_or_else(|| "the condition is false".into());
                        return PirStmt::Assert {
                            cond,
                            message,
                            line,
                        };
                    }
                }
                if let Expr::Field { value, field, .. } = callee.as_ref()
                    && let Expr::Ident { name, .. } = value.as_ref()
                    && name == "mem"
                    && field == "limit"
                {
                    return self.lower_mem_limit(args);
                }
                PirStmt::Expr(self.lower_expr(expr).0)
            }
            Expr::For { kind, body, .. } => self.lower_for(kind, body),
            _ => PirStmt::Expr(self.lower_expr(expr).0),
        }
    }

    fn lower_print_args(&mut self, args: &[(bool, Expr)]) -> Vec<PirPrintPart> {
        let mut parts = Vec::new();
        for (idx, (_, e)) in args.iter().enumerate() {
            if idx > 0 {
                parts.push(PirPrintPart::Lit(" ".to_owned()));
            }
            parts.extend(self.lower_print_arg(e));
        }
        parts
    }

    fn lower_mem_limit(&mut self, args: &[(bool, Expr)]) -> PirStmt {
        let limit_bytes = match args.first() {
            Some((_, Expr::Int { value, unit, .. })) => {
                let base = u64::try_from(*value).unwrap_or(65_536);
                let mult = unit
                    .as_deref()
                    .and_then(prpl_stdlib::parse_mem_unit_multiplier)
                    .unwrap_or(1);
                base.saturating_mul(mult)
            }
            Some((_, Expr::Str { parts, .. })) => {
                if let [StrPart::Literal(s)] = parts.as_slice() {
                    prpl_stdlib::parse_mem_size_str(s).unwrap_or(65_536)
                } else {
                    65_536
                }
            }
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
            )) => vec![PirStmt::Expr(self.lower_expr(e).0)],
            Some((_, other)) => vec![PirStmt::Expr(self.lower_expr(other).0)],
            None => Vec::new(),
        };
        PirStmt::MemLimit { limit_bytes, body }
    }

    fn lower_for(&mut self, kind: &ForKind, body: &Block) -> PirStmt {
        match kind {
            ForKind::While(cond) => PirStmt::While {
                cond: self.lower_expr(cond).0,
                body: self.lower_block(body),
            },
            ForKind::Forever => PirStmt::Forever {
                body: self.lower_block(body),
            },
            ForKind::Each { pat, iter, cap } => self.lower_for_each(pat, iter, cap.as_ref(), body),
        }
    }

    fn lower_for_range(
        &mut self,
        var: &str,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        cap_opt: Option<usize>,
        body: &Block,
    ) -> PirStmt {
        let (s, _) = self.lower_expr(start);
        let (raw_e, _) = self.lower_expr(end);
        let e = if inclusive {
            PirExpr::Binary {
                op: BinOp::Add,
                left: Box::new(raw_e),
                right: Box::new(PirExpr::Int(1)),
                ty: Ty::Int,
            }
        } else {
            raw_e
        };
        let saved = self.vars.clone();
        self.vars.insert(var.to_owned(), Ty::Int);
        let b = self.lower_block(body);
        self.vars = saved;
        if let Some(cap_n) = cap_opt {
            return PirStmt::CapFor {
                var: var.to_owned(),
                start: s,
                end: e,
                cap: cap_n,
                body: b,
            };
        }
        PirStmt::ForRange {
            var: var.to_owned(),
            start: s,
            end: e,
            body: b,
        }
    }

    fn lower_for_each(
        &mut self,
        pat: &Pattern,
        iter: &Expr,
        cap: Option<&CapSpec>,
        body: &Block,
    ) -> PirStmt {
        let cap_opt = cap.map(|c| match c {
            CapSpec::Fixed(v) => usize::try_from(*v).unwrap_or(0),
            CapSpec::Auto => 0,
        });
        if let Pattern::Ident(var) = pat {
            if let Expr::Range {
                start,
                end,
                inclusive,
                ..
            } = iter
            {
                return self.lower_for_range(var, start, end, *inclusive, cap_opt, body);
            }
            if cap_opt.is_none()
                && let Expr::Ident { name: list_var, .. } = iter
                && let Some(Ty::List(elem)) = self.vars.get(list_var).cloned()
                && let Ty::Record(record_name) = *elem
            {
                let saved = self.vars.clone();
                self.vars
                    .insert(var.clone(), Ty::Record(record_name.clone()));
                let b = self.lower_block(body);
                self.vars = saved;
                return PirStmt::ForRecordList {
                    var: var.clone(),
                    record_name,
                    list_var: list_var.clone(),
                    body: b,
                };
            }
        }
        let (iter_e, iter_ty) = self.lower_expr(iter);
        let elem_ty = match iter_ty {
            Ty::List(elem) => *elem,
            Ty::Text => Ty::Text,
            _ => Ty::Unknown,
        };
        let mut pat_names = Vec::new();
        collect_pattern_names(pat, &mut pat_names);
        let saved = self.vars.clone();
        for name in &pat_names {
            self.vars.insert(name.clone(), elem_ty.clone());
        }
        let b = self.lower_block(body);
        self.vars = saved;
        PirStmt::ForEach {
            pat_names,
            iter: iter_e,
            cap: cap_opt,
            body: b,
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
            Expr::Int { value, unit, .. } => (
                PirExpr::Int(scale_int_unit(*value, unit.as_deref())),
                Ty::Int,
            ),
            Expr::Float { value, unit, .. } => {
                if let Some(u) = unit {
                    (
                        PirExpr::Quantity {
                            value: *value,
                            unit: u.clone(),
                        },
                        Ty::Float,
                    )
                } else {
                    (PirExpr::Float(*value), Ty::Float)
                }
            }
            Expr::Bool { value, .. } => (PirExpr::Bool(*value), Ty::Bool),
            Expr::Null { .. } => (PirExpr::Null, Ty::Unknown),
            Expr::Str { parts, .. } => self.lower_str(parts),
            Expr::Ident { name, .. } => {
                let ty = self.vars.get(name).cloned().unwrap_or(Ty::Int);
                (PirExpr::Var(name.clone(), ty.clone()), ty)
            }
            Expr::List { items, .. } => self.lower_list(items),
            Expr::Record { fields, .. } => self.lower_record(fields),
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
            Expr::Range {
                start,
                end,
                inclusive,
                ..
            } => {
                let (s, _) = self.lower_expr(start);
                let (e, _) = self.lower_expr(end);
                (
                    PirExpr::Range {
                        start: Box::new(s),
                        end: Box::new(e),
                        inclusive: *inclusive,
                    },
                    Ty::List(Box::new(Ty::Int)),
                )
            }
            Expr::As { expr, ty, .. } => self.lower_as_expr(expr, ty),
            Expr::Is { expr, target, .. } => self.lower_is(expr, target),
            Expr::Or { left, action, .. } => self.lower_or(left, action),
            Expr::Pipe { left, right, .. } => self.lower_pipe(left, right),
            Expr::Call { callee, args, .. } => self.lower_call(callee, args),
            Expr::Field { value, field, .. } => self.lower_field(value, field),
            Expr::Index { value, indices, .. } => self.lower_index(value, indices),
            Expr::Lambda { params, body, .. } => self.lower_lambda(params, body),
            Expr::For { kind, body, .. } => {
                let stmt = self.lower_for(kind, body);
                (
                    PirExpr::ForExpr(Box::new(stmt)),
                    Ty::List(Box::new(Ty::Unknown)),
                )
            }
        }
    }

    fn lower_as_expr(&mut self, expr: &Expr, ty: &TypeExpr) -> (PirExpr, Ty) {
        let (inner, _) = self.lower_expr(expr);
        let target_ty = type_expr_to_ty(ty);
        (
            PirExpr::As {
                expr: Box::new(inner),
                target_ty: target_ty.clone(),
                target_name: type_expr_name(ty),
                type_args: extract_type_args(ty),
                limits: extract_type_limits(ty),
            },
            target_ty,
        )
    }

    fn lower_str(&mut self, parts: &[StrPart]) -> (PirExpr, Ty) {
        let has_interp = parts.iter().any(|p| matches!(p, StrPart::Interp(_)));
        if !has_interp {
            let mut s = String::new();
            for p in parts {
                if let StrPart::Literal(lit) = p {
                    s.push_str(lit);
                }
            }
            return (PirExpr::Text(s), Ty::Text);
        }
        let lowered = parts
            .iter()
            .map(|p| match p {
                StrPart::Literal(lit) => PirPrintPart::Lit(lit.clone()),
                StrPart::Interp(inner) => {
                    let (e, ty) = self.lower_expr(inner);
                    PirPrintPart::Expr(e, ty)
                }
            })
            .collect();
        (PirExpr::Format(lowered), Ty::Text)
    }

    fn lower_list(&mut self, items: &[(bool, Expr)]) -> (PirExpr, Ty) {
        let mut elem_ty = Ty::Unknown;
        let mut lowered = Vec::with_capacity(items.len());
        for (spread, item) in items {
            let (e, ty) = self.lower_expr(item);
            if elem_ty == Ty::Unknown {
                elem_ty = if *spread {
                    match ty {
                        Ty::List(inner) => *inner,
                        other => other,
                    }
                } else {
                    ty
                };
            }
            lowered.push((*spread, e));
        }
        (
            PirExpr::List {
                items: lowered,
                elem_ty: elem_ty.clone(),
            },
            Ty::List(Box::new(elem_ty)),
        )
    }

    fn lower_record(&mut self, fields: &[RecordFieldInit]) -> (PirExpr, Ty) {
        let lowered = fields
            .iter()
            .map(|f| match f {
                RecordFieldInit::Spread(e) => PirRecordField::Spread(self.lower_expr(e).0),
                RecordFieldInit::Field { name, value } => PirRecordField::Field {
                    name: name.clone(),
                    value: self.lower_expr(value).0,
                },
            })
            .collect();
        (
            PirExpr::RecordLit {
                fields: lowered,
                ty: Ty::Unknown,
            },
            Ty::Unknown,
        )
    }

    fn lower_is(&mut self, expr: &Expr, target: &IsTarget) -> (PirExpr, Ty) {
        let (inner, _) = self.lower_expr(expr);
        let pir_target = match target {
            IsTarget::Null => PirIsTarget::Null,
            IsTarget::Named { path, bindings } => {
                let mut names = Vec::new();
                for pat in bindings {
                    collect_pattern_names(pat, &mut names);
                }
                PirIsTarget::Named {
                    path: path.clone(),
                    bindings: names,
                }
            }
        };
        (
            PirExpr::Is {
                expr: Box::new(inner),
                target: pir_target,
            },
            Ty::Bool,
        )
    }

    fn lower_or(&mut self, left: &Expr, action: &OrAction) -> (PirExpr, Ty) {
        let (lv, lty) = self.lower_expr(left);
        let (fallback, pir_action) = match action {
            OrAction::Default(e) => (self.lower_expr(e).0, PirOrAction::Default),
            OrAction::Return(opt) => (
                PirExpr::Null,
                PirOrAction::Return(opt.as_ref().map(|e| Box::new(self.lower_expr(e).0))),
            ),
            OrAction::Exit(opt) => (
                PirExpr::Null,
                PirOrAction::Exit(opt.as_ref().map(|e| Box::new(self.lower_expr(e).0))),
            ),
            OrAction::Skip => (PirExpr::Null, PirOrAction::Skip),
            OrAction::Stop => (PirExpr::Null, PirOrAction::Stop),
        };
        let out_ty = match lty {
            Ty::Result(inner) => *inner,
            other => other,
        };
        (
            PirExpr::OrElse {
                left: Box::new(lv),
                fallback: Box::new(fallback),
                action: pir_action,
                ty: out_ty.clone(),
            },
            out_ty,
        )
    }

    fn lower_pipe(&mut self, left: &Expr, right: &Expr) -> (PirExpr, Ty) {
        let (lhs, _) = self.lower_expr(left);
        match right {
            Expr::Call { callee, args, .. } => {
                let mut all_args = Vec::with_capacity(args.len() + 1);
                all_args.push(lhs);
                for (_, a) in args {
                    all_args.push(self.lower_expr(a).0);
                }
                self.build_call_with_lowered_args(callee, all_args)
            }
            _ => self.build_call_with_lowered_args(right, vec![lhs]),
        }
    }

    fn lower_field(&mut self, value: &Expr, field: &str) -> (PirExpr, Ty) {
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
        let (base_e, _) = self.lower_expr(value);
        (
            PirExpr::FieldExpr {
                base: Box::new(base_e),
                field: field.to_owned(),
                ty: Ty::Unknown,
            },
            Ty::Unknown,
        )
    }

    fn lower_index(&mut self, value: &Expr, indices: &[IndexItem]) -> (PirExpr, Ty) {
        let (base, bty) = self.lower_expr(value);
        let elem_ty = match &bty {
            Ty::List(e) => (**e).clone(),
            _ => Ty::Int,
        };
        if indices.len() == 1
            && let IndexItem::Single(e) = &indices[0]
        {
            let idx_expr = self.lower_expr(e).0;
            return (
                PirExpr::Index {
                    base: Box::new(base),
                    index: Box::new(idx_expr),
                    ty: elem_ty.clone(),
                },
                elem_ty,
            );
        }
        let items = indices
            .iter()
            .map(|item| match item {
                IndexItem::Single(e) => PirIndexItem::Single(self.lower_expr(e).0),
                IndexItem::Slice {
                    start,
                    end,
                    inclusive,
                } => PirIndexItem::Slice {
                    start: start.as_ref().map(|e| Box::new(self.lower_expr(e).0)),
                    end: end.as_ref().map(|e| Box::new(self.lower_expr(e).0)),
                    inclusive: *inclusive,
                },
            })
            .collect();
        (
            PirExpr::Slice {
                base: Box::new(base),
                items,
                ty: bty.clone(),
            },
            bty,
        )
    }

    fn lower_lambda(
        &mut self,
        params: &[(Pattern, Option<TypeExpr>)],
        body: &LambdaBody,
    ) -> (PirExpr, Ty) {
        let saved = self.vars.clone();
        let mut lowered_params = Vec::with_capacity(params.len());
        for (idx, (pat, ty_opt)) in params.iter().enumerate() {
            let ty = ty_opt.as_ref().map_or(Ty::Unknown, type_expr_to_ty);
            let name = pattern_primary_name(pat).unwrap_or_else(|| format!("__p{idx}"));
            let mut all = Vec::new();
            collect_pattern_names(pat, &mut all);
            for n in all {
                self.vars.insert(n, ty.clone());
            }
            lowered_params.push((name, ty));
        }
        let (pir_body, ret_ty) = match body {
            LambdaBody::Expr(e) => {
                let (le, lt) = self.lower_expr(e);
                (vec![PirStmt::Return(Some(le))], lt)
            }
            LambdaBody::Block(b) => (self.lower_block(b), Ty::Unknown),
        };
        self.vars = saved;
        (
            PirExpr::Lambda {
                params: lowered_params,
                body: pir_body,
                ret_ty: ret_ty.clone(),
            },
            ret_ty,
        )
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
        if let Expr::Ident { name, .. } = callee
            && name == "len"
            && let Some((_, Expr::Ident { name: list_var, .. })) = args.first()
        {
            return (PirExpr::ListLen(list_var.clone()), Ty::Int);
        }
        let lowered_args: Vec<PirExpr> = args
            .iter()
            .map(|(spread, a)| {
                let e = self.lower_expr(a).0;
                if *spread {
                    PirExpr::Spread(Box::new(e))
                } else {
                    e
                }
            })
            .collect();
        self.build_call_with_lowered_args(callee, lowered_args)
    }

    fn build_call_with_lowered_args(&mut self, callee: &Expr, args: Vec<PirExpr>) -> (PirExpr, Ty) {
        match callee {
            Expr::Ident { name, .. } => {
                let ret_ty = self.infer_call_ret_ty(name);
                (
                    PirExpr::Call {
                        callee: name.clone(),
                        args,
                        ret_ty: ret_ty.clone(),
                    },
                    ret_ty,
                )
            }
            Expr::Field { value, field, .. } => {
                let (recv, _) = self.lower_expr(value);
                let ret_ty = infer_method_ret_ty(value, field);
                (
                    PirExpr::MethodCall {
                        receiver: Box::new(recv),
                        method: field.clone(),
                        args,
                        ret_ty: ret_ty.clone(),
                    },
                    ret_ty,
                )
            }
            other => {
                let (ce, _) = self.lower_expr(other);
                (
                    PirExpr::IndirectCall {
                        callee: Box::new(ce),
                        args,
                        ret_ty: Ty::Unknown,
                    },
                    Ty::Unknown,
                )
            }
        }
    }

    fn infer_call_ret_ty(&self, name: &str) -> Ty {
        match name {
            "print" | "assert" | "sleep" | "write" | "write_csv" => Ty::Void,
            "div" | "int" | "len" | "byte_len" | "now_ms" | "now_ns" => Ty::Int,
            "float" | "sqrt" | "pow" => Ty::Float,
            "text" | "env" => Ty::Text,
            "read" => Ty::Data,
            "read_lines" | "read_chunks" => Ty::List(Box::new(Ty::Text)),
            other => self
                .checked
                .functions
                .get(other)
                .map_or(Ty::Int, |s| s.ret.clone()),
        }
    }
}

fn infer_method_ret_ty(receiver: &Expr, method: &str) -> Ty {
    if let Expr::Ident { name, .. } = receiver {
        match (name.as_str(), method) {
            ("http" | "db" | "fs", _) | ("json" | "csv", "parse" | "read") => return Ty::Data,
            ("text" | "json" | "csv", "stringify" | "write" | "join" | "trim") => return Ty::Text,
            ("math" | "stats", _) => return Ty::Float,
            ("bits", _) | ("mem", "used" | "peak" | "rss_bytes") => return Ty::Int,
            _ => {}
        }
    }
    Ty::Unknown
}

fn body_may_wait(stmts: &[PirStmt]) -> bool {
    stmts.iter().any(|s| match s {
        PirStmt::Yield(_) | PirStmt::CapFor { .. } => true,
        PirStmt::ForEach { cap, body, .. } => cap.is_some() || body_may_wait(body),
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
        PirStmt::Let { value, .. }
        | PirStmt::LetPattern { value, .. }
        | PirStmt::Assign { value, .. }
        | PirStmt::AssignTarget { value, .. }
        | PirStmt::Expr(value)
        | PirStmt::Return(Some(value)) => expr_may_wait(value),
        _ => false,
    })
}

fn expr_may_wait(expr: &PirExpr) -> bool {
    match expr {
        PirExpr::Call { callee, args, .. } => callee == "sleep" || args.iter().any(expr_may_wait),
        PirExpr::MethodCall { receiver, args, .. } => {
            let is_async_mod = matches!(
                receiver.as_ref(),
                PirExpr::Var(name, _) if matches!(name.as_str(), "http" | "db" | "fs" | "board" | "gpu")
            );
            is_async_mod || expr_may_wait(receiver) || args.iter().any(expr_may_wait)
        }
        PirExpr::ForExpr(stmt) => body_may_wait(std::slice::from_ref(stmt.as_ref())),
        PirExpr::OrElse { left, fallback, .. } => expr_may_wait(left) || expr_may_wait(fallback),
        PirExpr::Binary { left, right, .. } => expr_may_wait(left) || expr_may_wait(right),
        PirExpr::Unary { expr: inner, .. }
        | PirExpr::As { expr: inner, .. }
        | PirExpr::Is { expr: inner, .. } => expr_may_wait(inner),
        _ => false,
    }
}

fn extract_fn_decorators(
    decs: &[prpl_syntax::ast::Decorator],
    fn_name: &str,
) -> (
    bool,
    bool,
    bool,
    bool,
    Option<String>,
    Option<String>,
    Vec<String>,
) {
    let is_isolated = decs.iter().any(|d| d.name == "isolate");
    let is_gpu = decs.iter().any(|d| d.name == "gpu");
    let is_checkpoint = decs.iter().any(|d| d.name == "checkpoint");
    let is_decorator = decs.iter().any(|d| d.name == "decorator");
    let stage_name = decs.iter().find_map(|d| {
        if d.name == "stage" {
            d.args.first().and_then(extract_plain_str)
        } else {
            None
        }
    });
    let span_name = decs.iter().find_map(|d| {
        if d.name == "span" {
            Some(
                d.args
                    .first()
                    .and_then(extract_plain_str)
                    .unwrap_or_else(|| fn_name.to_owned()),
            )
        } else {
            None
        }
    });
    let user_decs = decs
        .iter()
        .filter(|d| {
            !matches!(
                d.name.as_str(),
                "decorator"
                    | "isolate"
                    | "idempotent"
                    | "stage"
                    | "span"
                    | "checkpoint"
                    | "gpu"
                    | "allow_mutation"
                    | "allow_unsafe"
                    | "ignore_metric"
                    | "doc"
                    | "pack"
                    | "align"
            )
        })
        .map(|d| d.name.clone())
        .collect();
    (
        is_isolated,
        is_gpu,
        is_checkpoint,
        is_decorator,
        stage_name,
        span_name,
        user_decs,
    )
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

fn limit_bound_f64(b: &LimitBound) -> Option<f64> {
    match b {
        #[allow(clippy::cast_precision_loss)]
        LimitBound::Int(n) => Some(*n as f64),
        LimitBound::Float(f) => Some(*f),
        LimitBound::Ident(_) => None,
    }
}

fn extract_type_limits(ty: &TypeExpr) -> Option<(Option<f64>, Option<f64>, Option<String>)> {
    if let TypeExpr::Limits {
        lo, hi, message, ..
    } = ty
    {
        Some((
            lo.as_ref().and_then(limit_bound_f64),
            hi.as_ref().and_then(limit_bound_f64),
            message.clone(),
        ))
    } else {
        None
    }
}

fn extract_type_args(ty: &TypeExpr) -> Vec<String> {
    match ty {
        TypeExpr::Named { args, .. } => args
            .iter()
            .filter_map(|a| match a {
                TypeArg::Text(s) | TypeArg::Unit(s) => Some(s.clone()),
                TypeArg::Int(n) => Some(n.to_string()),
                TypeArg::Float(f) => Some(f.to_string()),
                TypeArg::Type(_) => None,
            })
            .collect(),
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => extract_type_args(base),
        _ => Vec::new(),
    }
}
