//! Function call dispatch, overload resolution, decorators, closures, and frame execution.

use super::{Control, Vm, vm_mono_ns, vm_unix_ns};
use crate::value::Bindings;
use crate::value::{StreamOp, Value, size_deep_value};
use prpl_syntax::ast::{Expr, FnDecl, LambdaBody, Pattern, StrPart, TypeExpr};
use std::collections::BTreeMap;

impl Vm<'_> {
    pub(super) fn local_callback(&self, callee: &Expr) -> Option<&Value> {
        let Expr::Ident { name, .. } = callee else {
            return None;
        };
        self.lexical_value(name)
            .filter(|value| matches!(value, Value::Function(_) | Value::Closure { .. }))
    }

    fn push_call(&mut self, env: Bindings<Value>, line: usize) -> Result<usize, Control> {
        if self.call_depth >= prpl_constants::memory::VM_CALL_LIMIT {
            return Err(Control::Fault(crate::value::VmFault::new(
                prpl_diag::code::F008,
                line,
                prpl_diag::runtime::CALL_DEPTH,
            )));
        }
        self.call_depth += 1;
        let previous = std::mem::replace(&mut self.call_base, self.scopes.len());
        self.push_scope(env);
        Ok(previous)
    }

    fn pop_call(&mut self, previous: usize) -> Bindings<Value> {
        self.call_depth -= 1;
        self.call_base = previous;
        self.pop_scope().expect("active call")
    }

    pub(super) fn eval_call_values(
        &mut self,
        callee: &Expr,
        receiver: Option<Value>,
        args: Vec<Value>,
        line: usize,
    ) -> Result<Value, Control> {
        if receiver.is_none()
            && let Expr::Field { value, field, .. } = callee
            && let Expr::Ident { name: mod_name, .. } = value.as_ref()
        {
            if self.enums.contains_key(mod_name) {
                return Ok(Value::Enum {
                    enum_name: mod_name.clone(),
                    variant: field.clone(),
                    fields: args,
                });
            }
            if let Some(res) = self.call_module(mod_name, field, &args, line)? {
                return Ok(res);
            }
        }
        if let (Expr::Field { field, .. }, Some(recv)) = (callee, receiver) {
            if let Some(callable) = callable_field(&recv, field) {
                return self.invoke_value(callable, args, line);
            }
            if let Some(res) = self.eval_value_method(recv, field, &args, line)? {
                return Ok(res);
            }
        }
        if let Expr::Ident { name, .. } = callee
            && let Some(result) = self.call_named(name, &args, line)?
        {
            return Ok(result);
        }
        let target = self.eval_expr(callee)?;
        self.invoke_value(target, args, line)
    }

    fn call_named(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(overloads) = self.functions.get(name)
            && let Some(function) = self.select_overload(overloads, args)
        {
            return self.invoke_fn(&function, args, line).map(Some);
        }
        if self.cfg.forbid_io
            && let Some(op) = prpl_check::test_tiers::Restricted::builtin(name)
        {
            return Err(self.denied_access(op, line));
        }
        // Annotated bindings use gen_any_for_type. Unconstrained expressions default to int.
        if name == "any" && args.is_empty() {
            return Ok(Some(self.gen_any_int()));
        }
        if name == "any"
            && self.cfg.test_mode
            && let [Value::Int(index)] = args
            && let Ok(index) = usize::try_from(*index)
            && let Some(input) = self.cfg.test_inputs.get(index)
        {
            return Ok(Some(input.clone()));
        }
        if matches!(name, "dot_i8" | "norm2_i8") {
            self.step(line)?;
        }
        self.eval_builtin(name, args, line)
    }

    fn denied_access(&self, op: prpl_check::test_tiers::Restricted, line: usize) -> Control {
        let name = self.cfg.test_name.as_deref().unwrap_or_default();
        Control::Fault(crate::value::VmFault::new(
            prpl_diag::code::F007,
            line,
            op.message(name),
        ))
    }

    fn call_module(
        &mut self,
        module: &str,
        field: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if self.cfg.forbid_io
            && let Some(op) = prpl_check::test_tiers::Restricted::member(module, field)
        {
            return Err(self.denied_access(op, line));
        }
        if let Some(value) = self.eval_std_call(module, field, args, line)? {
            return Ok(Some(value));
        }
        self.try_call_module_fn(module, field, args, line)
    }

    fn try_call_module_fn(
        &mut self,
        mod_name: &str,
        field: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        let Some(module) = self.modules.get(mod_name) else {
            return Ok(None);
        };
        let Some(overloads) = module.functions.get(field) else {
            return Ok(None);
        };
        let Some(fd) = self.select_overload(overloads, args) else {
            return Ok(None);
        };
        let owner = std::mem::replace(
            &mut self.owner,
            std::borrow::Cow::Owned(mod_name.to_owned()),
        );
        // A module call only needs a new globals scope. Move immutable declarations
        // into the interpreter and return them even on a fault or early exit.
        let mut module = self.modules.remove(mod_name).expect("resolved module");
        self.swap_namespace(&mut module);
        let previous = std::mem::replace(&mut self.globals_index, self.scopes.len());
        self.push_scope(module.globals.clone());
        let res = self.invoke_fn(&fd, args, line);
        self.pop_scope();
        self.globals_index = previous;
        self.swap_namespace(&mut module);
        self.modules.insert(mod_name.to_owned(), module);
        self.owner = owner;
        res.map(Some)
    }

    fn swap_namespace(&mut self, module: &mut crate::pkg_loader::LoadedModule) {
        std::mem::swap(&mut self.functions, &mut module.functions);
        std::mem::swap(&mut self.records, &mut module.records);
        std::mem::swap(&mut self.enums, &mut module.enums);
        std::mem::swap(&mut self.modules, &mut module.deps);
    }

    pub(super) fn select_overload(
        &self,
        overloads: &[std::sync::Arc<FnDecl>],
        args: &[Value],
    ) -> Option<std::sync::Arc<FnDecl>> {
        if overloads.len() <= 1 {
            return overloads.first().cloned();
        }
        // A callback or container may have no runtime type tag to disambiguate
        // overloads. Fall back only within the candidates the checker considered.
        let mut viable = overloads.iter().filter(|fd| fd.accepts_count(args.len()));
        let first = viable.clone().next()?;
        for fd in &mut viable {
            let all_match = fd
                .params
                .iter()
                .zip(args.iter())
                .all(|(p, a)| self.value_matches_type_expr(a, &p.ty));
            if all_match {
                return Some(fd.clone());
            }
        }
        Some(first.clone())
    }

    fn value_matches_type_expr(&self, val: &Value, ty: &TypeExpr) -> bool {
        let TypeExpr::Named { path, .. } = ty else {
            return matches!(
                (val, ty),
                (
                    Value::List(_) | Value::InputList(_) | Value::FloatList(_),
                    TypeExpr::List(_)
                )
            );
        };
        let Some(name) = path.last() else {
            return false;
        };
        if let Some(matches) = val.matches_primitive(name) {
            return matches;
        }
        let (Value::Record(map), Some(td)) = (val, self.records.get(name)) else {
            return false;
        };
        let TypeExpr::Record(fields) = &td.ty else {
            return false;
        };
        fields
            .iter()
            .all(|f| f.optional || f.default.is_some() || map.contains_key(&f.name))
    }

    fn eval_argument_value(
        &mut self,
        param: &prpl_syntax::ast::Param,
        args: &[Value],
        idx: usize,
    ) -> Result<Value, Control> {
        if param.is_rest {
            Ok(Value::List(args.get(idx..).unwrap_or_default().to_vec()))
        } else if let Some(v) = args.get(idx) {
            Ok(v.clone())
        } else if let Some(def) = &param.default {
            self.eval_expr(def)
        } else {
            Ok(Value::Null)
        }
    }

    fn bind_arguments(
        &mut self,
        fd: &FnDecl,
        args: &[Value],
        symbols: &mut BTreeMap<String, usize>,
    ) -> Result<(), Control> {
        for (idx, param) in fd.params.iter().enumerate() {
            let val = self.eval_argument_value(param, args, idx)?;
            if let TypeExpr::Array { dims, .. } = &param.ty {
                super::arrays::constrain(&val, dims, param.line, symbols)?;
            }
            let pty = self.check_param_contract(param, &val)?;
            let lookup = |name: &str| self.records.get(name);
            let limits = prpl_syntax::aliases::parameter_limits(param, lookup);
            let nullable = prpl_syntax::aliases::optional_parameter_limits(param, lookup);
            let limits = limits.or(nullable);
            if let Some((name, limits)) = limits {
                let name = name.to_owned();
                let limits = if nullable.is_some() {
                    TypeExpr::Optional(Box::new(limits.clone()))
                } else {
                    limits.clone()
                };
                let checked = self.check_range(val, &limits, param.line)?;
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert_bounded(name, checked, &limits);
                }
            } else {
                let guard = prpl_syntax::range_guard::Guard::parameter(param, lookup);
                if let Some(g) = &guard {
                    crate::validate::guards::check(g, &val, &[], param.line)?;
                }
                self.bind_annotated(&param.pat, val, Some(&param.ty));
                self.retain_guard(&param.pat, guard);
            }
            if let Some(checked_ty) = pty {
                self.record_check_binding(&param.pat, &checked_ty, param.is_mut);
            }
        }
        Ok(())
    }

    fn exec_function_block(
        &mut self,
        fd: &FnDecl,
        symbols: &mut BTreeMap<String, usize>,
    ) -> Control {
        let control = self.exec_block(&fd.body);
        let Control::Return(value, line) = control else {
            return control;
        };
        if is_fallible_error_return(fd, &value) {
            return Control::Return(value.share_batch(), line);
        }
        if let Some(ret) = &fd.ret
            && let TypeExpr::Array { dims, .. } = &ret.ok_ty
            && let Err(fault) = super::arrays::constrain(&value, dims, line, symbols)
        {
            return fault;
        }
        if let Err(fault) = self.check_return_contract(fd, &value, line) {
            return fault;
        }
        let Some(limits) =
            prpl_syntax::aliases::return_limits(fd, |name| self.records.get(name)).cloned()
        else {
            if let Some(ret) = &fd.ret
                && !ret.is_yield
                && let Some(g) =
                    prpl_syntax::range_guard::Guard::compile(&ret.ok_ty, |n| self.records.get(n))
                && let Err(fault) = crate::validate::guards::check(&g, &value, &[], line)
            {
                return fault;
            }
            return Control::Return(value.share_batch(), line);
        };
        match self.check_range(value, &limits, line) {
            Ok(checked) => Control::Return(checked, line),
            Err(fault) => fault,
        }
    }

    pub(super) fn invoke_fn_with_mut(
        &mut self,
        fd: &FnDecl,
        args: &[Value],
        arg_idents: &[Option<String>],
        line: usize,
    ) -> Result<Value, Control> {
        self.step(line)?;
        let previous = self.push_call(Bindings::default(), line)?;
        let mut symbols = BTreeMap::new();
        let ctrl = match self.bind_arguments(fd, args, &mut symbols) {
            Ok(()) => self.exec_function_block(fd, &mut symbols),
            Err(failure) => {
                self.pop_call(previous);
                return Err(failure);
            }
        };
        let popped = self.pop_call(previous);
        for (idx, param) in fd.params.iter().enumerate() {
            if param.is_mut
                && let Pattern::Ident(pname) = &param.pat
                && let Some(Some(caller_name)) = arg_idents.get(idx)
                && let Some(updated) = popped.get(pname)
            {
                self.assign_var(caller_name, updated.clone());
            }
        }
        match ctrl {
            Control::Next => Ok(Value::Void),
            Control::Return(v, _) => Ok(v),
            other => Err(other),
        }
    }

    pub(super) fn invoke_fn(
        &mut self,
        fd: &FnDecl,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
        self.step(line)?;
        self.span_count += 1;
        let label = self.cfg.profile_name(&fd.name);
        let entry = self.fn_stats.entry(label.to_string()).or_insert((0, 0));
        entry.0 += 1;
        if self.cfg.telemetry_stream {
            use std::fmt::Write as _;
            let _ = writeln!(
                self.stderr,
                "{{\"name\": \"fn {label}\", \"kind\": \"span\"}}"
            );
        }
        if let Some(err_val) = self.check_failed_stage(fd) {
            return Ok(err_val);
        }
        // Apply user-defined @decorator wrappers bottom-up (S-DEC-4..6)
        let user_decs: Vec<std::sync::Arc<FnDecl>> = fd
            .decorators
            .iter()
            .rev()
            .filter_map(|d| {
                self.functions.get(&d.name).and_then(|fs| {
                    fs.iter()
                        .find(|cand| cand.decorators.iter().any(|cd| cd.name == "decorator"))
                        .cloned()
                })
            })
            .collect();
        if !user_decs.is_empty() {
            let mut inner_fd = fd.clone();
            inner_fd.decorators.clear();
            let mut wrapped = Value::Function(Box::new(inner_fd));
            for dec_fn in user_decs {
                wrapped = self.run_fn_body(&dec_fn, &[wrapped], line)?;
            }
            return self.invoke_value(wrapped, args.to_vec(), line);
        }
        if fd.ret.as_ref().is_some_and(|r| r.is_yield) {
            return Ok(Value::Stream(Box::new(StreamOp::Gen {
                fd: Box::new(fd.clone()),
                args: args.to_vec(),
                line,
            })));
        }
        let bytes_before = self.probe.bytes;
        let result = self.run_fn_body(fd, args, line);
        let delta = self.probe.bytes.saturating_sub(bytes_before);
        if let Some(stat) = self.fn_stats.get_mut(label.as_ref()) {
            stat.1 = stat.1.saturating_add(delta);
        }
        result
    }

    fn check_failed_stage(&self, fd: &FnDecl) -> Option<Value> {
        for dec in &fd.decorators {
            if dec.name == "stage"
                && let Some(Expr::Str { parts, .. }) = dec.args.first()
            {
                let mut stage_name = String::new();
                for p in parts {
                    if let StrPart::Literal(s) = p {
                        stage_name.push_str(s);
                    }
                }
                if self.cfg.failed_stages.contains(&stage_name) {
                    let mut fields = BTreeMap::new();
                    fields.insert("stage".to_owned(), Value::Text(stage_name.clone()));
                    return Some(Value::Err {
                        kind: "NodeError".to_owned(),
                        message: prpl_diag::runtime::stage_down(&stage_name),
                        fields,
                    });
                }
            }
        }
        None
    }

    fn record_memory_hint(&mut self, fd: &FnDecl) {
        for d in &fd.decorators {
            if d.name == "memory"
                && let Some(Expr::Str { parts, .. }) = d.args.first()
            {
                let hint: String = parts
                    .iter()
                    .filter_map(|p| match p {
                        StrPart::Literal(s) => Some(s.as_str()),
                        StrPart::Interp(_) => None,
                    })
                    .collect();
                if !hint.is_empty() {
                    self.pkg_mem_hints.insert(self.owner.to_string(), hint);
                }
            }
        }
    }

    pub(super) fn run_fn_body(
        &mut self,
        fd: &FnDecl,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
        let saved = self
            .cfg
            .memory
            .as_ref()
            .and_then(|plan| plan.owners.get(&fd.name))
            .map(|name| std::mem::replace(&mut self.owner, std::borrow::Cow::Borrowed(name)));
        self.record_memory_hint(fd);
        let result = self.execute_body(fd, args, line);
        if let Some(old) = saved {
            self.owner = old;
        }
        result
    }

    fn execute_body(&mut self, fd: &FnDecl, args: &[Value], line: usize) -> Result<Value, Control> {
        let mut cur_fd = fd.clone();
        let mut cur_args = args.to_vec();
        let mut cur_line = line;
        loop {
            match self.execute_one_frame(&cur_fd, &cur_args, cur_line) {
                Ok(v) => return Ok(v),
                Err(Control::TailCall { name, args, line }) => {
                    let Some(cands) = self.functions.get(&name).cloned() else {
                        return Err(Control::Fault(crate::value::VmFault::new(
                            prpl_diag::code::F009,
                            line,
                            prpl_diag::runtime::CALL_DEPTH,
                        )));
                    };
                    cur_fd = Self::pick_tail_overload(&cands, &args, line)?;
                    cur_args = args;
                    cur_line = line;
                }
                Err(other) => return Err(other),
            }
        }
    }

    fn pick_tail_overload(
        cands: &[std::sync::Arc<FnDecl>],
        args: &[Value],
        line: usize,
    ) -> Result<FnDecl, Control> {
        for cand in cands {
            if cand.params.len() == args.len() {
                return Ok((**cand).clone());
            }
        }
        cands.first().map(|c| (**c).clone()).ok_or_else(|| {
            Control::Fault(crate::value::VmFault::new(
                prpl_diag::code::F009,
                line,
                prpl_diag::runtime::CALL_DEPTH,
            ))
        })
    }

    #[allow(clippy::too_many_lines)]
    fn execute_one_frame(
        &mut self,
        fd: &FnDecl,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
        let previous = self.push_call(Bindings::default(), line)?;
        let is_isolated = fd.decorators.iter().any(|d| d.name == "isolate");
        let is_gen = fd.ret.as_ref().is_some_and(|r| r.is_yield);
        let saved_consumer = if is_gen {
            None
        } else {
            self.stream_consumer.take()
        };
        self.push_mem_scope();
        let mut symbols = BTreeMap::new();
        if let Err(failure) = self.bind_arguments(fd, args, &mut symbols) {
            if !is_gen {
                self.stream_consumer = saved_consumer;
            }
            self.pop_call(previous);
            self.pop_mem_scope(0);
            return Err(failure);
        }
        self.in_fn_depth += 1;
        let start_mono = vm_mono_ns();
        let start_unix = vm_unix_ns();
        let custom_span = fn_custom_span_name(fd);
        let display = if self
            .cfg
            .memory
            .as_ref()
            .is_some_and(|p| p.owners.contains_key(&fd.name))
        {
            fd.name
                .strip_prefix("__m")
                .and_then(|rest| rest.split_once("__"))
                .map_or(fd.name.as_str(), |(_, name)| name)
        } else {
            fd.name.as_str()
        };
        let span_label = custom_span.as_deref().unwrap_or(display);
        let span_id = if custom_span.is_some() || self.otel_enabled() {
            self.enter_vm_span(span_label)
        } else {
            String::new()
        };
        let prev_tco = self.tail_call_eligible;
        self.tail_call_eligible = is_tco_eligible(fd, is_isolated, is_gen, &span_id);
        let ctrl = self.exec_function_block(fd, &mut symbols);
        self.tail_call_eligible = prev_tco;
        let elapsed = vm_mono_ns().saturating_sub(start_mono);
        *self
            .fn_timings_ns
            .entry(self.cfg.profile_name(&fd.name).into_owned())
            .or_insert(0) += elapsed;
        if !span_id.is_empty() {
            self.exit_vm_span(span_label, &span_id, start_mono, start_unix);
        }
        self.in_fn_depth = self.in_fn_depth.saturating_sub(1);
        self.pop_call(previous);
        if !is_gen {
            self.stream_consumer = saved_consumer;
        }
        match ctrl {
            Control::Next => {
                self.pop_mem_scope(0);
                Ok(Value::Void)
            }
            Control::Return(v, _) => {
                self.pop_mem_scope(size_deep_value(&v));
                Ok(v)
            }
            Control::Fault(f) if is_isolated => {
                self.pop_mem_scope(0);
                let mut fields = BTreeMap::new();
                fields.insert("code".to_owned(), Value::Text(f.code.to_owned()));
                Ok(Value::Err {
                    kind: "Fault".to_owned(),
                    message: f.message,
                    fields,
                })
            }
            other => {
                self.pop_mem_scope(0);
                Err(other)
            }
        }
    }

    pub(crate) fn invoke_value(
        &mut self,
        val: Value,
        args: Vec<Value>,
        line: usize,
    ) -> Result<Value, Control> {
        if let Value::Function(declaration) = val {
            return self.invoke_fn(&declaration, &args, line);
        }
        let Value::Closure {
            params,
            declaration,
            body,
            env,
        } = val
        else {
            return Ok(Value::Null);
        };
        self.step(line)?;
        for ((_, plan, check_ty), arg) in params.iter().zip(&args) {
            if let Some(ty) = check_ty {
                self.check_type_contract(arg, ty, declaration)?;
            } else if let Some(guard) = plan {
                crate::validate::guards::check(guard, arg, &[], declaration)?;
            }
        }
        let previous = self.push_call(*env, line)?;
        for ((pat, plan, check_ty), arg) in params.into_iter().zip(args) {
            self.bind_pattern(&pat, arg);
            self.retain_guard(&pat, plan);
            if let Some(ty) = check_ty {
                self.record_check_binding(&pat, &ty, false);
            }
        }
        let prev_tco = self.tail_call_eligible;
        self.tail_call_eligible = false;
        let res = match body {
            LambdaBody::Expr(e) => self.eval_expr(&e),
            LambdaBody::Block(b) => match self.exec_block(&b) {
                Control::Next => Ok(Value::Void),
                Control::Return(v, _) => Ok(v),
                other => Err(other),
            },
        };
        self.tail_call_eligible = prev_tco;
        self.pop_call(previous);
        res
    }
}

fn fn_custom_span_name(fd: &FnDecl) -> Option<String> {
    fd.decorators.iter().find_map(|d| {
        if d.name != "span" {
            return None;
        }
        let sname = d
            .args
            .first()
            .and_then(|e| {
                if let Expr::Str { parts, .. } = e {
                    let s: String = parts
                        .iter()
                        .filter_map(|p| match p {
                            StrPart::Literal(t) => Some(t.as_str()),
                            StrPart::Interp(_) => None,
                        })
                        .collect();
                    Some(s)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| fd.name.clone());
        Some(sname)
    })
}

fn callable_field(receiver: &Value, field: &str) -> Option<Value> {
    let Value::Record(fields) = receiver else {
        return None;
    };
    let value = fields.get(field)?;
    matches!(value, Value::Closure { .. } | Value::Function(_)).then(|| value.clone())
}

fn is_plain_tco_ret(ty: &prpl_syntax::ast::TypeExpr) -> bool {
    matches!(
        ty,
        prpl_syntax::ast::TypeExpr::Named { path, args }
            if args.is_empty()
                && matches!(
                    path.as_slice(),
                    [n] if matches!(n.as_str(), "int" | "float" | "bool" | "text" | "void")
                )
    )
}

fn is_tco_eligible(fd: &FnDecl, is_isolated: bool, is_gen: bool, span_id: &str) -> bool {
    !is_isolated
        && !is_gen
        && span_id.is_empty()
        && !block_has_defer(&fd.body)
        && fd.params.iter().all(|p| !p.is_mut)
        && fd
            .ret
            .as_ref()
            .is_none_or(|r| r.err_ty.is_none() && is_plain_tco_ret(&r.ok_ty))
}

fn block_has_defer(block: &prpl_syntax::ast::Block) -> bool {
    use prpl_syntax::ast::Stmt;
    use prpl_syntax::visitor::{AstVisitor, walk_block, walk_stmt};
    struct DeferFinder(bool);
    impl AstVisitor for DeferFinder {
        fn visit_stmt(&mut self, stmt: &Stmt) {
            if matches!(stmt, Stmt::Defer { .. }) {
                self.0 = true;
            } else if !self.0 {
                walk_stmt(self, stmt);
            }
        }
    }
    let mut finder = DeferFinder(false);
    walk_block(&mut finder, block);
    finder.0
}

fn is_fallible_error_return(fd: &FnDecl, value: &Value) -> bool {
    let Some(err_ty) = fd.ret.as_ref().and_then(|r| r.err_ty.as_ref()) else {
        return false;
    };
    if matches!(value, Value::Err { .. }) {
        return true;
    }
    let Value::Enum { enum_name, .. } = value else {
        return false;
    };
    enum_name.ends_with("Error") || matches_named_type(err_ty, enum_name)
}

fn matches_named_type(ty: &prpl_syntax::ast::TypeExpr, name: &str) -> bool {
    use prpl_syntax::ast::TypeExpr;
    match ty {
        TypeExpr::Named { path, .. } => path.last().is_some_and(|p| p == name),
        TypeExpr::Union(items) => items.iter().any(|item| matches_named_type(item, name)),
        TypeExpr::Mapped(_)
        | TypeExpr::Literal(_, _)
        | TypeExpr::Indexed { .. }
        | TypeExpr::Record(_)
        | TypeExpr::Fn { .. }
        | TypeExpr::List(_)
        | TypeExpr::Array { .. }
        | TypeExpr::Optional(_)
        | TypeExpr::Limits { .. }
        | TypeExpr::Check { .. }
        | TypeExpr::Intersection(_) => false,
    }
}
