//! Declaration lowering (types, externs, functions, tests, proves) and wait analysis.

use super::{
    LowerCtx, collect_pattern_names, extract_plain_str, extract_type_limits, pattern_primary_name,
    type_expr_name, type_expr_to_ty,
};
use crate::{PirExpr, PirExternFn, PirFieldCheck, PirFn, PirProve, PirStmt, PirTest, PirTypeCheck};
use prpl_check::{Ty, WaitKind};
use prpl_syntax::ast::{Expr, ExternDecl, FnDecl, Pattern, ProveDecl, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

impl LowerCtx<'_> {
    fn field_checks(&mut self, core: &TypeExpr) -> Vec<PirFieldCheck> {
        let TypeExpr::Record(fields) = core else {
            return Vec::new();
        };
        fields
            .iter()
            .map(|f| PirFieldCheck {
                exact_optional: f.optional && f.projected.is_some(),
                literal: literal(&f.ty),
                info: prpl_check::FieldInfo::from_decl(f, type_expr_to_ty(&f.ty), None, None),
                base: self.cast_name(&f.ty),
                limits: extract_type_limits(&f.ty),
            })
            .collect()
    }

    // The top-level limits already have explicit slots in As and PirFieldCheck.
    pub(super) fn cast_name(&mut self, ty: &TypeExpr) -> String {
        match ty {
            TypeExpr::Limits { base, .. } => self.schema_name(base),
            _ => self.schema_name(ty),
        }
    }

    fn container_name(&mut self, ty: &TypeExpr) -> String {
        match ty {
            TypeExpr::List(elem) => format!("{}[]", self.schema_name(elem)),
            TypeExpr::Array { elem, dims } => {
                format!("{}{}", self.schema_name(elem), "[]".repeat(dims.len()))
            }
            TypeExpr::Optional(elem) => format!("{}?", self.schema_name(elem)),
            _ => type_expr_name(ty),
        }
    }

    // Keep references to named declarations instead of recursively expanding aliases.
    // Internal keys cannot be written as PRPL type names.
    pub(super) fn schema_name(&mut self, ty: &TypeExpr) -> String {
        if matches!(
            ty,
            TypeExpr::List(_) | TypeExpr::Optional(_) | TypeExpr::Named { .. }
        ) {
            return self.container_name(ty);
        }
        let Some(check) = self.lower_schema(ty, vec![]) else {
            return type_expr_name(ty);
        };
        let name = format!("#schema{}", self.nested_checks.len());
        self.nested_checks.insert(name.clone(), check);
        name
    }
}

fn literal(ty: &TypeExpr) -> Option<prpl_syntax::ast::LiteralType> {
    if let TypeExpr::Literal(value, _) = ty {
        Some(value.clone())
    } else {
        None
    }
}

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

// The PRPL call path boxes wider integers. The foreign interface still
// passes pointer-width and 64-bit scalars in the existing integer slots.
fn foreign_type(ty: &TypeExpr) -> Ty {
    if let TypeExpr::Named { path, args } = ty
        && args.is_empty()
        && let [name] = path.as_slice()
        && matches!(name.as_str(), "usize" | "isize" | "u64")
    {
        return Ty::Int;
    }
    type_expr_to_ty(ty)
}

pub(super) fn lower_extern(ex: &ExternDecl) -> PirExternFn {
    let params = ex
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let name = pattern_primary_name(&p.pat).unwrap_or_else(|| format!("arg{i}"));
            (name, foreign_type(&p.ty))
        })
        .collect();
    let ret = ex.ret.as_ref().map_or(Ty::Void, |r| foreign_type(&r.ok_ty));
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
        TypeExpr::Mapped(_)
        | TypeExpr::Literal(_, _)
        | TypeExpr::Indexed { .. }
        | TypeExpr::Record(_)
        | TypeExpr::Fn { .. }
        | TypeExpr::List(_)
        | TypeExpr::Array { .. }
        | TypeExpr::Union(_)
        | TypeExpr::Intersection(_) => false,
    }
}

impl LowerCtx<'_> {
    fn lower_checked_body(&mut self, fd: &FnDecl) -> Vec<PirStmt> {
        let lookup = |name: &str| self.declarations.get(name).copied();
        let ret_check = fd
            .ret
            .as_ref()
            .filter(|ret| {
                !ret.is_yield
                    && (self.has_check(&ret.ok_ty)
                        || ret.err_ty.as_ref().is_some_and(|e| self.has_check(e)))
            })
            .map(|ret| {
                let ty = match &ret.err_ty {
                    Some(err_ty) => TypeExpr::Union(vec![ret.ok_ty.clone(), err_ty.clone()]),
                    None => ret.ok_ty.clone(),
                };
                (ty, ret.err_ty.is_some())
            });
        let yield_check = fd
            .ret
            .as_ref()
            .filter(|ret| ret.is_yield && self.has_check(&ret.ok_ty))
            .map(|ret| ret.ok_ty.clone());
        let limits = if ret_check.is_some() {
            None
        } else {
            prpl_syntax::aliases::return_limits(fd, lookup).and_then(extract_type_limits)
        };
        let plan = if ret_check.is_some() || yield_check.is_some() {
            None
        } else {
            fd.ret
                .as_ref()
                .filter(|ret| ret.is_yield || limits.is_none())
                .and_then(|ret| prpl_syntax::range_guard::Guard::compile(&ret.ok_ty, lookup))
        };
        let saved_return_check = std::mem::replace(&mut self.return_check_ty, ret_check);
        let saved_yield_check = std::mem::replace(&mut self.yield_check_ty, yield_check);
        let body = if fd.ret.as_ref().is_some_and(|ret| ret.is_yield) {
            self.lower_function_block(&fd.body, None, None, plan)
        } else {
            let fallible = fd.ret.as_ref().is_some_and(|ret| ret.err_ty.is_some());
            self.lower_function_block(&fd.body, limits, plan.map(|g| (g, fallible)), None)
        };
        self.return_check_ty = saved_return_check;
        self.yield_check_ty = saved_yield_check;
        body
    }

    pub(super) fn lower_fn(
        &mut self,
        fd: &FnDecl,
        outer_decs: &[prpl_syntax::ast::Decorator],
    ) -> PirFn {
        let saved = self.vars.clone();
        let saved_validated = self.validated_types.clone();
        let sig = self.checked.functions.get(&fd.name);
        let mut params = Vec::new();
        let mut param_defaults = Vec::new();
        let mut param_setup_ends = Vec::new();
        let mut body = Vec::new();
        let mut mut_params = Vec::new();
        let has_rest_param = fd.params.last().is_some_and(|p| p.is_rest);
        let slots = self.parameter_slots(fd.params.iter().map(|p| &p.pat));
        for (idx, (p, slot)) in fd.params.iter().zip(slots).enumerate() {
            let inferred = sig.and_then(|s| s.params.get(idx));
            params.push(self.lower_parameter(slot, p, inferred, &mut body));
            param_setup_ends.push(body.len());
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
        let ret = if fd
            .ret
            .as_ref()
            .and_then(|r| self.declared_bits(&r.ok_ty))
            .is_some_and(prpl_syntax::bitwise::IntFormat::needs_word)
        {
            Ty::Unknown
        } else {
            ret
        };
        let is_generator = fd.ret.as_ref().is_some_and(|r| r.is_yield);
        let mut combined_decs = outer_decs.to_vec();
        combined_decs.extend(fd.decorators.iter().cloned());
        let annotations = extract_fn_decorators(&combined_decs, &fd.name, &self.custom_decorators);
        let markers = self.extract_compiler_markers(&combined_decs);
        let previous = self.space;
        if let Some(space) = annotations.space {
            self.space = space;
        }
        let arrays = crate::array::ArraySignature::lower(fd, self.space);
        body.extend(self.lower_checked_body(fd));
        self.space = previous;
        let wait_kind = if is_generator || body_may_wait(&body) {
            WaitKind::MayWait
        } else {
            WaitKind::Sync
        };
        self.vars = saved;
        self.validated_types = saved_validated;
        PirFn {
            name: self.unique_fn_name(&fd.name),
            params,
            param_defaults,
            param_setup_ends,
            arrays,
            has_rest_param,
            has_quantity_signature: fd.params.iter().any(|p| is_quantity(&p.ty))
                || fd.ret.as_ref().is_some_and(|r| is_quantity(&r.ok_ty)),
            mut_params,
            ret,
            wait_kind,
            is_generator,
            is_isolated: annotations.is_isolated,
            is_gpu: annotations.space.is_some(),
            is_checkpoint: annotations.is_checkpoint,
            stage_name: annotations.stage_name,
            span_name: annotations.span_name,
            decorators: annotations.decorators,
            is_decorator: annotations.is_decorator,
            markers,
            body,
        }
    }

    fn extract_compiler_markers(
        &mut self,
        decs: &[prpl_syntax::ast::Decorator],
    ) -> crate::CompilerMarkers {
        let mut markers = crate::CompilerMarkers::default();
        for dec in decs {
            match dec.name.as_str() {
                "pure" => markers.is_pure = true,
                "hot" => markers.is_hot = true,
                "cold" => markers.is_cold = true,
                "noalias" => markers.is_noalias = true,
                "const_eval" => markers.is_const_eval = true,
                "align" => {
                    if let Some(Expr::Int { value, .. }) = dec.args.first()
                        && (1..=4096).contains(value)
                        && let Ok(v) = u32::try_from(*value)
                    {
                        markers.align_bytes = Some(v);
                    }
                }
                "verify" => match dec.args.as_slice() {
                    [post] => {
                        let (post_e, _) = self.lower_expr(post);
                        markers.verify_contracts.push((PirExpr::Bool(true), post_e));
                    }
                    [pre, post] => {
                        let (pre_e, _) = self.lower_expr(pre);
                        let (post_e, _) = self.lower_expr(post);
                        markers.verify_contracts.push((pre_e, post_e));
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        markers
    }

    // A discarded or destructured argument still occupies one positional
    // slot. Keep internal names distinct from all visible parameter/capture names.
    pub(super) fn parameter_slots<'p>(
        &self,
        patterns: impl Iterator<Item = &'p Pattern> + Clone,
    ) -> Vec<String> {
        let mut names = Vec::new();
        for pat in patterns.clone() {
            collect_pattern_names(pat, &mut names);
        }
        let bound = names.into_iter().collect::<BTreeSet<_>>();
        patterns
            .enumerate()
            .map(|(index, pat)| {
                if let Pattern::Ident(name) = pat
                    && name != "_"
                {
                    return name.clone();
                }
                let mut slot = format!("__arg{index}");
                while bound.contains(&slot) || self.vars.contains_key(&slot) {
                    slot.push('_');
                }
                slot
            })
            .collect()
    }

    pub(super) fn unpack_parameter(
        &mut self,
        slot: &str,
        pat: &Pattern,
        ty: &Ty,
        body: &mut Vec<PirStmt>,
    ) {
        let mut names = Vec::new();
        collect_pattern_names(pat, &mut names);
        let pattern = self.lower_pattern(pat);
        for n in &names {
            self.vars.insert(n.clone(), Ty::Unknown);
        }
        body.push(PirStmt::LetPattern {
            names,
            pattern,
            ty: ty.clone(),
            value: PirExpr::Var(slot.to_owned(), ty.clone()),
        });
    }

    fn guard_parameter(
        &mut self,
        slot: &str,
        ty: &Ty,
        p: &prpl_syntax::ast::Param,
        limits: Option<(&str, &TypeExpr)>,
        body: &mut Vec<PirStmt>,
    ) -> Option<prpl_syntax::range_guard::Guard> {
        let parameter = PirExpr::Var(slot.to_owned(), ty.clone());
        let pty = super::checks::param_type_expr(p);
        if self.has_check(&pty) {
            let checked = self.check_type_expr(parameter, &pty, false, p.line);
            body.push(PirStmt::Expr(checked));
            return None;
        }
        if let Some((_, annotation)) = limits
            && let Some((bounds, scalar)) = super::stmt::scalar_limits(annotation)
        {
            body.push(PirStmt::Expr(super::stmt::checked_range(
                parameter, bounds, scalar, p.line,
            )));
            return None;
        }
        let guard = prpl_syntax::range_guard::Guard::parameter(p, |name| {
            self.declarations.get(name).copied()
        })?;
        body.push(PirStmt::Expr(super::stmt::checked_contract(
            parameter,
            guard.clone(),
            false,
            p.line,
        )));
        Some(guard)
    }

    fn lower_parameter(
        &mut self,
        slot: String,
        p: &prpl_syntax::ast::Param,
        inferred: Option<&Ty>,
        body: &mut Vec<PirStmt>,
    ) -> (String, Ty) {
        let lookup = |name: &str| self.declarations.get(name).copied();
        let limits = prpl_syntax::aliases::parameter_limits(p, lookup);
        let annotation = limits
            .or_else(|| prpl_syntax::aliases::optional_parameter_limits(p, lookup))
            .map(|(_, ty)| ty)
            .or_else(|| prpl_syntax::aliases::scalar_alias(&p.ty, lookup));
        let explicit_ty = type_expr_to_ty(annotation.unwrap_or(&p.ty));
        let narrow = self.declared_bits(&p.ty);
        let ty = if narrow.is_some_and(prpl_syntax::bitwise::IntFormat::needs_word) {
            Ty::Unknown
        } else if narrow.is_some() {
            Ty::Int
        } else if explicit_ty == Ty::Unknown {
            inferred.cloned().unwrap_or(Ty::Unknown)
        } else {
            explicit_ty
        };
        let guard = self.guard_parameter(&slot, &ty, p, limits, body);
        if matches!(&p.pat, Pattern::Ident(name) if name == "_") {
            return (slot, ty);
        }
        if let Pattern::Ident(name) = &p.pat {
            if let Some((_, annotation)) = limits {
                self.vars
                    .insert_bounded(name.clone(), ty.clone(), annotation);
            } else if let Some(bits) = narrow {
                self.vars.insert_narrow(name.clone(), ty.clone(), bits);
            } else if let Some(contract) =
                prpl_syntax::record_contract::RecordContract::resolve(&p.ty, |name| {
                    self.declarations.get(name).copied()
                })
            {
                self.vars.insert_record(name.clone(), ty.clone(), contract);
            } else {
                self.vars.insert(name.clone(), ty.clone());
            }
            self.vars
                .container_bits(name, &p.ty, |key| self.declarations.get(key).copied());
            if let Some(guard) = guard {
                self.vars.set_guard(name, guard);
            }
            let pty = super::checks::param_type_expr(p);
            self.record_validated_type(name, &pty, p.is_mut);
            (name.clone(), ty)
        } else {
            self.unpack_parameter(&slot, &p.pat, &ty, body);
            if let Some(plan) = guard {
                plan.bind(&p.pat, &mut |name, part| self.vars.set_guard(name, part));
            }
            (slot, ty)
        }
    }

    pub(super) fn lower_type_check(
        &mut self,
        td: &prpl_syntax::ast::TypeDecl,
    ) -> Option<PirTypeCheck> {
        let type_params: Vec<String> = td.tparams.iter().map(|tp| tp.name.clone()).collect();
        self.lower_schema(&td.ty, type_params)
    }

    fn lower_schema(&mut self, ty: &TypeExpr, type_params: Vec<String>) -> Option<PirTypeCheck> {
        let mut check = None;
        let mut inner = ty;
        if let TypeExpr::Check {
            base,
            param,
            cond,
            message,
        } = inner
        {
            let saved = self.vars.clone();
            let saved_validated = self.validated_types.clone();
            self.vars.insert(param.clone(), Ty::Unknown);
            for tp in &type_params {
                self.vars.insert(tp.clone(), Ty::Text);
            }
            let (cond_pir, _) = self.lower_expr(cond);
            self.vars = saved;
            self.validated_types = saved_validated;
            check = Some((param.clone(), Box::new(cond_pir), message.clone()));
            inner = base;
        }
        let limits = extract_type_limits(inner);
        let core = match inner {
            TypeExpr::Limits { base, .. } => base.as_ref(),
            other => other,
        };
        let fields = self.field_checks(core);
        let base = self.container_name(core);
        let alternatives = match core {
            TypeExpr::Union(items) => items.iter().map(|item| self.schema_name(item)).collect(),
            _ => Vec::new(),
        };
        if matches!(
            core,
            TypeExpr::Named { .. }
                | TypeExpr::List(_)
                | TypeExpr::Array { .. }
                | TypeExpr::Optional(_)
                | TypeExpr::Union(_)
                | TypeExpr::Literal(..)
        ) || base == "record"
            || check.is_some()
            || limits.is_some()
            || fields.iter().any(|f| f.limits.is_some())
        {
            Some(PirTypeCheck {
                axes: match core {
                    TypeExpr::Array { dims, .. } => dims.clone(),
                    _ => Vec::new(),
                },
                literal: literal(core),
                discriminator: match core {
                    TypeExpr::Union(members) => {
                        prpl_syntax::record_contract::Discriminator::resolve(members, |name| {
                            self.declarations.get(name).copied()
                        })
                    }
                    _ => None,
                },
                index: prpl_syntax::record_contract::RecordContract::resolve(core, |name| {
                    self.declarations.get(name).copied()
                }),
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
        let saved_validated = self.validated_types.clone();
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
        self.validated_types = saved_validated;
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
        let saved_validated = self.validated_types.clone();
        let body = self.lower_block(&pd.body);
        self.vars = saved;
        self.validated_types = saved_validated;
        PirProve {
            line: pd.line,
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
        PirStmt::LoadCsv { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Return(None)
        | PirStmt::Print(_)
        | PirStmt::Assert { .. }
        | PirStmt::Exit(_) => false,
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
        PirExpr::ForExpr(stmt, _) => body_may_wait(std::slice::from_ref(stmt.as_ref())),
        PirExpr::OrElse { left, fallback, .. } => expr_may_wait(left) || expr_may_wait(fallback),
        PirExpr::Binary { left, right, .. } => expr_may_wait(left) || expr_may_wait(right),
        PirExpr::Unary { expr: inner, .. }
        | PirExpr::As { expr: inner, .. }
        | PirExpr::Is { expr: inner, .. } => expr_may_wait(inner),
        PirExpr::Int(_)
        | PirExpr::Word { .. }
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Format(_)
        | PirExpr::Var(_, _)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
        | PirExpr::IndirectCall { .. }
        | PirExpr::Index { .. }
        | PirExpr::Slice { .. }
        | PirExpr::Quantity { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::Spread(_) => false,
    }
}

#[derive(Default)]
struct FunctionDecorators {
    is_isolated: bool,
    space: Option<crate::array::MemorySpace>,
    is_checkpoint: bool,
    is_decorator: bool,
    stage_name: Option<String>,
    span_name: Option<String>,
    decorators: Vec<String>,
}

fn extract_fn_decorators(
    decs: &[prpl_syntax::ast::Decorator],
    fn_name: &str,
    custom: &BTreeSet<String>,
) -> FunctionDecorators {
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
            custom.contains(&d.name)
                || !matches!(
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
                        | "pure"
                        | "hot"
                        | "cold"
                        | "noalias"
                        | "const_eval"
                        | "verify"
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
    FunctionDecorators {
        is_isolated,
        space: is_gpu.then_some(crate::array::MemorySpace::Device),
        is_checkpoint,
        is_decorator,
        stage_name,
        span_name,
        decorators: user_decs,
    }
}

#[test]
fn decorator_fields_are_independent() {
    fn check_case(mask: usize, stage: Option<&str>, span: Option<&str>, custom: &[&str]) {
        use prpl_syntax::{ast::Item, parse};
        use std::fmt::Write as _;
        let enabled = |bit: usize| mask & (1 << bit) != 0;
        let flags = ["isolate", "gpu", "checkpoint", "decorator"];
        let mut source = String::new();
        for (bit, flag) in flags.iter().enumerate() {
            if enabled(bit) {
                writeln!(source, "@{flag}").unwrap();
            }
        }
        if let Some(name) = stage {
            writeln!(source, "@stage(`{name}`)").unwrap();
        }
        if let Some(name) = span {
            writeln!(source, "@span(`{name}`)").unwrap();
        }
        for name in custom {
            writeln!(source, "@{name}").unwrap();
        }
        source.push_str("fn sample() {}");
        let parsed = parse(&source, "annotations.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let Item::FnDecl(f) = &parsed.program.items[0] else {
            panic!("{source}")
        };
        let names = BTreeSet::from(["retry".to_owned()]);
        let got = extract_fn_decorators(&f.decorators, &f.name, &names);
        assert_eq!(got.is_isolated, enabled(0));
        assert_eq!(
            got.space,
            enabled(1).then_some(crate::array::MemorySpace::Device)
        );
        assert_eq!(got.is_checkpoint, enabled(2));
        assert_eq!(got.is_decorator, enabled(3));
        assert_eq!(got.stage_name.as_deref(), stage);
        assert_eq!(got.span_name.as_deref(), span);
        assert_eq!(got.decorators, custom);
    }
    let mut cases = 0;
    for mask in 0..16 {
        for stage in [None, Some(""), Some("build")] {
            for span in [None, Some(""), Some("lower")] {
                for custom in [&[][..], &["retry"], &["wrap", "retry"]] {
                    check_case(mask, stage, span, custom);
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 432);
}
