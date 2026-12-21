//! Function call dispatch, overload resolution, decorators, closures, and frame execution.

use super::{Control, Vm, vm_mono_ns, vm_unix_ns};
use crate::value::{StreamOp, Value, size_deep_value};
use prpl_syntax::ast::{Expr, FnDecl, LambdaBody, Pattern, StrPart, TypeExpr};
use prpl_syntax::bindings::Bindings;
use std::collections::BTreeMap;

impl Vm<'_> {
    pub(super) fn eval_call_values(
        &mut self,
        callee: &Expr,
        args: Vec<Value>,
        line: usize,
    ) -> Result<Value, Control> {
        if let Expr::Field { value, field, .. } = callee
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
        if let Expr::Field { value, field, .. } = callee {
            let recv = self.eval_expr(value)?;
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
        // Annotated bindings use gen_any_for_type. Unconstrained expressions default to int.
        if name == "any" && args.is_empty() {
            return Ok(Some(self.gen_any_int()));
        }
        if matches!(name, "dot_i8" | "norm2_i8") {
            self.step(line)?;
        }
        self.eval_builtin(name, args, line)
    }

    fn call_module(
        &mut self,
        module: &str,
        field: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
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
                    self.pkg_mem_hints.insert(mod_name.to_owned(), hint);
                }
            }
        }
        let bytes_before = self.probe.bytes;
        // A module call only needs a new globals scope. Move immutable declarations
        // into the interpreter and return them even on a fault or early exit.
        let mut module = self.modules.remove(mod_name).expect("resolved module");
        self.swap_namespace(&mut module);
        self.scopes.push(module.globals.clone());
        let res = self.invoke_fn(&fd, args, line);
        self.scopes.pop();
        self.swap_namespace(&mut module);
        self.modules.insert(mod_name.to_owned(), module);
        let alloc_delta = self.probe.bytes.saturating_sub(bytes_before);
        *self.pkg_bytes.entry(mod_name.to_owned()).or_insert(0) += alloc_delta;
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
        for fd in overloads {
            if fd.params.len() != args.len() {
                continue;
            }
            let all_match = fd
                .params
                .iter()
                .zip(args.iter())
                .all(|(p, a)| self.value_matches_type_expr(a, &p.ty));
            if all_match {
                return Some(fd.clone());
            }
        }
        overloads.first().cloned()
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

    fn bind_arguments(&mut self, fd: &FnDecl, args: &[Value]) -> Result<(), Control> {
        for (idx, param) in fd.params.iter().enumerate() {
            let val = if param.is_rest {
                Value::List(args.get(idx..).unwrap_or_default().to_vec())
            } else if let Some(v) = args.get(idx) {
                v.clone()
            } else if let Some(def) = &param.default {
                self.eval_expr(def)?
            } else {
                Value::Null
            };
            let limits =
                prpl_syntax::aliases::parameter_limits(param, |name| self.records.get(name));
            if let Some((name, limits)) = limits {
                let name = name.to_owned();
                let limits = limits.clone();
                let checked = self.check_range(val, &limits, param.line)?;
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert_bounded(name, checked, &limits);
                }
            } else {
                self.bind_pattern(&param.pat, val);
            }
        }
        Ok(())
    }

    fn exec_function_block(&mut self, fd: &FnDecl) -> Control {
        let control = self.exec_block(&fd.body);
        let Control::Return(value, line) = control else {
            return control;
        };
        let Some(limits) =
            prpl_syntax::aliases::return_limits(fd, |name| self.records.get(name)).cloned()
        else {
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
        self.scopes.push(Bindings::default());
        let ctrl = match self.bind_arguments(fd, args) {
            Ok(()) => self.exec_function_block(fd),
            Err(failure) => {
                self.scopes.pop();
                return Err(failure);
            }
        };
        let popped = self.scopes.pop().unwrap_or_default();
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
        let entry = self.fn_stats.entry(fd.name.clone()).or_insert((0, 0));
        entry.0 += 1;
        if self.cfg.telemetry_stream {
            use std::fmt::Write as _;
            let _ = writeln!(
                self.stderr,
                "{{\"name\": \"fn {}\", \"kind\": \"span\"}}",
                fd.name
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
                wrapped = self.run_fn_body(&dec_fn, &[wrapped])?;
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
        let result = self.run_fn_body(fd, args);
        let delta = self.probe.bytes.saturating_sub(bytes_before);
        if let Some(stat) = self.fn_stats.get_mut(&fd.name) {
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

    pub(super) fn run_fn_body(&mut self, fd: &FnDecl, args: &[Value]) -> Result<Value, Control> {
        let is_isolated = fd.decorators.iter().any(|d| d.name == "isolate");
        let is_gen = fd.ret.as_ref().is_some_and(|r| r.is_yield);
        let saved_consumer = if is_gen {
            None
        } else {
            self.stream_consumer.take()
        };
        self.scopes.push(Bindings::default());
        self.push_mem_scope();
        if let Err(failure) = self.bind_arguments(fd, args) {
            if !is_gen {
                self.stream_consumer = saved_consumer;
            }
            self.scopes.pop();
            self.pop_mem_scope(0);
            return Err(failure);
        }
        self.in_fn_depth += 1;
        let start_mono = vm_mono_ns();
        let start_unix = vm_unix_ns();
        let custom_span = fn_custom_span_name(fd);
        let span_label = custom_span.as_deref().unwrap_or(fd.name.as_str());
        let span_id = if custom_span.is_some() || self.otel_enabled() {
            self.enter_vm_span(span_label)
        } else {
            String::new()
        };
        let ctrl = self.exec_function_block(fd);
        let elapsed = vm_mono_ns().saturating_sub(start_mono);
        *self.fn_timings_ns.entry(fd.name.clone()).or_insert(0) += elapsed;
        if !span_id.is_empty() {
            self.exit_vm_span(span_label, &span_id, start_mono, start_unix);
        }
        self.in_fn_depth = self.in_fn_depth.saturating_sub(1);
        self.scopes.pop();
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
        let Value::Closure { params, body, env } = val else {
            return Ok(Value::Null);
        };
        self.step(line)?;
        self.scopes.push(env);
        for (pat, arg) in params.iter().zip(args) {
            self.bind_pattern(pat, arg);
        }
        let res = match body {
            LambdaBody::Expr(e) => self.eval_expr(&e),
            LambdaBody::Block(b) => match self.exec_block(&b) {
                Control::Next => Ok(Value::Void),
                Control::Return(v, _) => Ok(v),
                other => Err(other),
            },
        };
        self.scopes.pop();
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
