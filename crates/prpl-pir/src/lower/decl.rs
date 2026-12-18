//! Declaration lowering (types, externs, functions, tests, proves) and wait analysis.

use super::{
    LowerCtx, collect_pattern_names, extract_plain_str, extract_type_limits, pattern_primary_name,
    type_expr_name, type_expr_to_ty,
};
use crate::{PirExpr, PirExternFn, PirFieldCheck, PirFn, PirProve, PirStmt, PirTest, PirTypeCheck};
use prpl_check::{Ty, WaitKind};
use prpl_syntax::ast::{Expr, ExternDecl, FnDecl, Pattern, ProveDecl, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn collect_type_meta(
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

const C_SCALAR_NAMES: &[(&str, &str)] = &[
    ("bool", "bool"),
    ("f32", "float"),
    ("f64", "double"),
    ("float", "double"),
    ("i16", "int16_t"),
    ("i32", "int32_t"),
    ("i64", "int64_t"),
    ("i8", "int8_t"),
    ("int", "int64_t"),
    ("isize", "intptr_t"),
    ("text", "const char *"),
    ("u16", "uint16_t"),
    ("u32", "uint32_t"),
    ("u64", "uint64_t"),
    ("u8", "uint8_t"),
    ("usize", "size_t"),
];

fn type_expr_c_scalar(ty: &TypeExpr) -> Option<&'static str> {
    match ty {
        TypeExpr::Named { path, .. } => {
            let name = path.last()?.as_str();
            C_SCALAR_NAMES
                .binary_search_by_key(&name, |(key, _)| *key)
                .ok()
                .map(|index| C_SCALAR_NAMES[index].1)
        }
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => type_expr_c_scalar(base),
        _ => None,
    }
}

pub(super) fn lower_extern(ex: &ExternDecl) -> PirExternFn {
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

fn is_quantity(ty: &TypeExpr) -> bool {
    match ty {
        TypeExpr::Named { args, .. } => {
            matches!(args.as_slice(), [prpl_syntax::ast::TypeArg::Unit(_)])
        }
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } | TypeExpr::Optional(base) => {
            is_quantity(base)
        }
        _ => false,
    }
}

impl LowerCtx<'_> {
    pub(super) fn lower_fn(
        &mut self,
        fd: &FnDecl,
        outer_decs: &[prpl_syntax::ast::Decorator],
    ) -> PirFn {
        let saved = self.vars.clone();
        let sig = self.checked.functions.get(&fd.name);
        let mut params = Vec::new();
        let mut param_defaults = Vec::new();
        let mut body = Vec::new();
        let mut mut_params = Vec::new();
        let has_rest_param = fd.params.last().is_some_and(|p| p.is_rest);
        for (idx, p) in fd.params.iter().enumerate() {
            let inferred = sig.and_then(|s| s.params.get(idx));
            params.push(self.lower_parameter(idx, p, inferred, &mut body));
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
        let limits =
            prpl_syntax::aliases::return_limits(fd, |name| self.declarations.get(name).copied())
                .and_then(extract_type_limits);
        body.extend(self.lower_function_block(&fd.body, limits));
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
            has_quantity_signature: fd.params.iter().any(|p| is_quantity(&p.ty))
                || fd.ret.as_ref().is_some_and(|r| is_quantity(&r.ok_ty)),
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

    fn lower_parameter(
        &mut self,
        idx: usize,
        p: &prpl_syntax::ast::Param,
        inferred: Option<&Ty>,
        body: &mut Vec<PirStmt>,
    ) -> (String, Ty) {
        let limits =
            prpl_syntax::aliases::parameter_limits(p, |name| self.declarations.get(name).copied());
        let explicit_ty = type_expr_to_ty(limits.map_or(&p.ty, |(_, ty)| ty));
        let ty = if explicit_ty == Ty::Unknown {
            inferred.cloned().unwrap_or(Ty::Unknown)
        } else {
            explicit_ty
        };
        if let Pattern::Ident(name) = &p.pat {
            if let Some((_, annotation)) = limits
                && let Some(bounds) = extract_type_limits(annotation)
            {
                let parameter = PirExpr::Var(name.clone(), ty.clone());
                body.push(PirStmt::Expr(super::stmt::checked_range(
                    parameter, bounds, p.line,
                )));
                self.vars
                    .insert_bounded(name.clone(), ty.clone(), annotation);
            } else {
                self.vars.insert(name.clone(), ty.clone());
            }
            (name.clone(), ty)
        } else {
            let mut names = Vec::new();
            collect_pattern_names(&p.pat, &mut names);
            for n in &names {
                self.vars.insert(n.clone(), Ty::Unknown);
            }
            (format!("__pat{idx}"), ty)
        }
    }

    pub(super) fn lower_type_check(
        &mut self,
        td: &prpl_syntax::ast::TypeDecl,
    ) -> Option<PirTypeCheck> {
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
        let alternatives = match core {
            TypeExpr::Union(items) => items.iter().map(type_expr_name).collect(),
            _ => Vec::new(),
        };
        if matches!(
            core,
            TypeExpr::Named { .. } | TypeExpr::List(_) | TypeExpr::Optional(_) | TypeExpr::Union(_)
        ) || base == "record"
            || check.is_some()
            || limits.is_some()
            || fields.iter().any(|f| f.limits.is_some())
        {
            Some(PirTypeCheck {
                base,
                alternatives,
                type_params,
                limits,
                fields,
                check,
            })
        } else {
            None
        }
    }

    pub(super) fn lower_test(&mut self, td: &prpl_syntax::ast::TestDecl) -> PirTest {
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

    pub(super) fn lower_prove(&mut self, pd: &ProveDecl) -> PirProve {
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
                    | "mutate_skip"
                    | "ignore_metric"
                    | "doc"
                    | "pack"
                    | "align"
                    | "memory"
                    | "pin"
                    | "bound"
                    | "unit"
                    | "integration"
                    | "e2e"
                    | "retry"
                    | "trace"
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
