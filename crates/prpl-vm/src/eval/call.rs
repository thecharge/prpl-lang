//! Function call dispatch, overload resolution, decorators, closures, and frame execution.

use super::{Control, Vm, vm_mono_ns, vm_unix_ns};
use crate::value::{StreamOp, Value, size_deep_value};
use prpl_syntax::ast::{Expr, FnDecl, LambdaBody, Pattern, StrPart, TypeExpr};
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
            if let Some(res) = self.eval_std_call(mod_name, field, &args, line)? {
                return Ok(res);
            }
            if let Some(res) = self.try_call_module_fn(mod_name, field, &args, line)? {
                return Ok(res);
            }
        }
        if let Expr::Field { value, field, .. } = callee {
            let recv = self.eval_expr(value)?;
            if let Value::Record(ref m) = recv
                && let Some(callable) = m.get(field).cloned()
                && matches!(callable, Value::Closure { .. })
            {
                return self.invoke_value(callable, args, line);
            }
            if let Some(res) = self.eval_value_method(recv, field, &args, line)? {
                return Ok(res);
            }
        }
        if let Expr::Ident { name, .. } = callee {
            if let Some(overloads) = self.functions.get(name).cloned()
                && let Some(fd) = self.select_overload(&overloads, &args)
            {
                return self.invoke_fn(&fd, &args, line);
            }
            if let Some(res) = self.eval_builtin(name, &args, line)? {
                return Ok(res);
            }
        }
        let target = self.eval_expr(callee)?;
        self.invoke_value(target, args, line)
    }

    fn try_call_module_fn(
        &mut self,
        mod_name: &str,
        field: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        let Some(module) = self.modules.get(mod_name).cloned() else {
            return Ok(None);
        };
        let Some(overloads) = module.functions.get(field).cloned() else {
            return Ok(None);
        };
        let Some(fd) = self.select_overload(&overloads, args) else {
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
        let saved_fns = std::mem::replace(&mut self.functions, module.functions);
        let saved_recs = std::mem::replace(&mut self.records, module.records);
        let saved_enums = std::mem::replace(&mut self.enums, module.enums);
        let saved_mods = std::mem::replace(&mut self.modules, module.deps);
        self.scopes.push(module.globals);
        let res = self.invoke_fn(&fd, args, line);
        self.scopes.pop();
        self.functions = saved_fns;
        self.records = saved_recs;
        self.enums = saved_enums;
        self.modules = saved_mods;
        let alloc_delta = self.probe.bytes.saturating_sub(bytes_before);
        *self.pkg_bytes.entry(mod_name.to_owned()).or_insert(0) += alloc_delta;
        res.map(Some)
    }

    pub(super) fn select_overload(&self, overloads: &[FnDecl], args: &[Value]) -> Option<FnDecl> {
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
        match (val, ty) {
            (Value::Int(_), TypeExpr::Named { path, .. })
                if path.last().map(String::as_str) == Some("int") =>
            {
                true
            }
            (Value::Float(_), TypeExpr::Named { path, .. })
                if path.last().map(String::as_str) == Some("float") =>
            {
                true
            }
            (Value::Text(_), TypeExpr::Named { path, .. })
                if path.last().map(String::as_str) == Some("text") =>
            {
                true
            }
            (Value::Bool(_), TypeExpr::Named { path, .. })
                if path.last().map(String::as_str) == Some("bool") =>
            {
                true
            }
            (Value::Record(map), TypeExpr::Named { path, .. }) => {
                if let Some(name) = path.last()
                    && let Some(td) = self.records.get(name)
                    && let TypeExpr::Record(fields) = &td.ty
                {
                    return fields
                        .iter()
                        .all(|f| f.optional || f.default.is_some() || map.contains_key(&f.name));
                }
                false
            }
            (Value::List(_), TypeExpr::List(_)) => true,
            _ => false,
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
        self.scopes.push(BTreeMap::new());
        for (idx, param) in fd.params.iter().enumerate() {
            let val = if param.is_rest {
                Value::List(args.get(idx..).map_or_else(Vec::new, ToOwned::to_owned))
            } else if let Some(v) = args.get(idx) {
                v.clone()
            } else if let Some(def) = &param.default {
                self.eval_expr(def)?
            } else {
                Value::Null
            };
            self.bind_pattern(&param.pat, val);
        }
        let ctrl = self.exec_block(&fd.body);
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
            Control::Return(v) => Ok(v),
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
        let user_decs: Vec<FnDecl> = fd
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
            let mut wrapped = Value::Closure {
                params: inner_fd.params.iter().map(|p| p.pat.clone()).collect(),
                body: LambdaBody::Block(inner_fd.body.clone()),
                env: BTreeMap::new(),
            };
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
                        message: format!("stage {stage_name} is down"),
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
        self.scopes.push(BTreeMap::new());
        self.push_mem_scope();
        for (idx, param) in fd.params.iter().enumerate() {
            let val = if param.is_rest {
                Value::List(args.get(idx..).map_or_else(Vec::new, ToOwned::to_owned))
            } else if let Some(v) = args.get(idx) {
                v.clone()
            } else if let Some(def) = &param.default {
                match self.eval_expr(def) {
                    Ok(v) => v,
                    Err(c) => {
                        if !is_gen {
                            self.stream_consumer = saved_consumer;
                        }
                        self.scopes.pop();
                        self.pop_mem_scope(0);
                        return Err(c);
                    }
                }
            } else {
                Value::Null
            };
            self.bind_pattern(&param.pat, val);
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
        let ctrl = self.exec_block(&fd.body);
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
            Control::Return(v) => {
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
                Control::Return(v) => Ok(v),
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
