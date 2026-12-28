//! Statement execution, loops (`for`/`cap`), `mem.limit`, `gpu.run`, and layout introspection.

mod nested;
mod stores;

use super::ops::apply_binary;
use super::pattern::is_any_call;
use super::{Control, Vm};
use crate::value::Bindings;
use crate::value::{Value, VmFault, show_value, size_deep_value, size_of_value};
use prpl_stdlib::MemBoundary;
use prpl_syntax::ast::{
    AssignOp, Block, CapSpec, ElseBranch, Expr, ForKind, IndexItem, Pattern, RecordFieldInit, Stmt,
    TypeExpr,
};
use prpl_syntax::range_guard::Guard;
use std::fmt::Write as _;

fn is_range_copy(pat: &Pattern, iter: &Expr, body: &Block) -> bool {
    matches!((pat, iter, body.stmts.as_slice()),
        (Pattern::Ident(binding), Expr::Range { .. }, [Stmt::Yield { value: Expr::Ident { name, .. }, .. }])
        if name == binding)
}

impl Vm<'_> {
    pub(super) fn exec_block(&mut self, block: &Block) -> Control {
        self.scopes.push(Bindings::default());
        let control = self.exec_statements(&block.stmts);
        self.scopes.pop();
        control
    }

    // At entry the bindings must remain available to main after script cleanup.
    pub(super) fn exec_statements<'s>(
        &mut self,
        stmts: impl IntoIterator<Item = &'s Stmt>,
    ) -> Control {
        let mut defers = Vec::new();
        let mut exit_ctrl = Control::Next;

        for stmt in stmts {
            if let Stmt::Defer { expr, .. } = stmt {
                defers.push(expr);
                continue;
            }
            let c = self.exec_stmt(stmt);
            if !matches!(c, Control::Next) {
                exit_ctrl = c;
                break;
            }
        }

        // Run every registered action in reverse order, keeping the first fault (S-CTL-11/12).
        for expr in defers.into_iter().rev() {
            if let Err(failure @ (Control::Fault(_) | Control::MemFull(_))) = self.eval_expr(expr)
                && !matches!(exit_ctrl, Control::Fault(_) | Control::MemFull(_))
            {
                exit_ctrl = failure;
            }
        }
        exit_ctrl
    }

    pub(crate) fn exec_stmt(&mut self, stmt: &Stmt) -> Control {
        if self.cfg.statement_coverage {
            if let Some((file, slot)) = prpl_syntax::coverage::decode_marker(stmt) {
                self.covered_lines.insert((file.to_owned(), slot));
                return Control::Next;
            }
        } else if self.in_fn_depth > 0 && !self.current_file.is_empty() {
            self.covered_lines.insert((
                self.current_file.clone(),
                prpl_syntax::coverage::stmt_line(stmt),
            ));
        }
        match stmt {
            Stmt::Let {
                pat,
                ty,
                value,
                line,
                ..
            } => self.exec_let(pat, ty.as_ref(), value, *line),
            Stmt::Assign {
                target,
                op,
                value,
                line,
            } => self.exec_assign(target, *op, value, *line),
            Stmt::If {
                cond,
                then_block,
                else_branch,
                line,
            } => self.exec_if(cond, then_block, else_branch.as_ref(), *line),
            Stmt::Return { value, line } => self.exec_return(value.as_ref(), *line),
            Stmt::Yield { value, line } => self.exec_yield(value, *line),
            Stmt::Exit { message, .. } => {
                match message
                    .as_ref()
                    .map(|expr| self.eval_expr(expr))
                    .transpose()
                {
                    Ok(value) => Control::Exit(value.as_ref().map(show_value)),
                    Err(control) => control,
                }
            }
            Stmt::Skip { .. } => Control::Skip,
            Stmt::Stop { .. } => Control::Stop,
            Stmt::Expr { expr, line } => self.exec_expression(expr, *line),
            Stmt::Defer { .. } => Control::Next,
        }
    }

    fn exec_expression(&mut self, expr: &Expr, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        // A statement loop yields directly into its surrounding collector.
        let result = match expr {
            Expr::For { kind, body, line } => self.run_loop(kind, body, *line),
            _ => self.eval_expr(expr),
        };
        result.map_or_else(|c| c, |_| Control::Next)
    }

    fn exec_let(
        &mut self,
        pat: &Pattern,
        ty: Option<&TypeExpr>,
        value: &Expr,
        line: usize,
    ) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        let mut v = match self.eval_binding_value(value, ty, line) {
            Ok(val) => val,
            Err(c) => return c,
        };
        if let Some(TypeExpr::Array { dims, .. }) = ty
            && let Err(fault) = super::arrays::check(&v, dims, line)
        {
            return fault;
        }
        if let (Value::Record(map), Some(TypeExpr::Named { path, .. })) = (&v, ty)
            && let Some(tname) = path.last()
        {
            v = self.apply_record_defaults(map.clone(), tname);
        }
        let limits =
            ty.and_then(|t| prpl_syntax::aliases::binding_limits(t, |name| self.records.get(name)));
        if let Some(limits) = limits
            .filter(|t| prpl_syntax::aliases::is_scalar_range(t))
            .cloned()
        {
            v = match self.check_range(v, &limits, line) {
                Ok(value) => value,
                Err(fault) => return fault,
            };
            if let Pattern::Ident(name) = pat
                && name != "_"
                && let Some(scope) = self.scopes.last_mut()
            {
                scope.insert_bounded(name.clone(), v, &limits);
                return Control::Next;
            }
        }
        let guard = match ty {
            Some(annotation) => Guard::compile(annotation, |n| self.records.get(n)),
            None => self.inferred_guard(value),
        };
        if let Some(g) = &guard
            && let Err(fault) = crate::validate::guards::check(g, &v, &[], line)
        {
            return fault;
        }
        self.bind_local(pat, ty, value, v);
        self.retain_guard(pat, guard);
        Control::Next
    }

    fn bind_local(&mut self, pat: &Pattern, ty: Option<&TypeExpr>, expr: &Expr, value: Value) {
        if ty.is_none() && self.bind_bits(pat, &value, self.operand_bits(expr)) {
            return;
        }
        if ty.is_none()
            && let Pattern::Ident(name) = pat
            && name != "_"
            && matches!(
                value,
                Value::List(_) | Value::FloatList(_) | Value::InputList(_)
            )
            && let rank @ 1.. = self.array_rank(expr)
            && let Some(scope) = self.scopes.last_mut()
        {
            scope.insert_array(name.clone(), value, rank);
        } else {
            self.bind_annotated(pat, value, ty);
        }
    }

    pub(super) fn bind_annotated(&mut self, pat: &Pattern, value: Value, ty: Option<&TypeExpr>) {
        if let Some(annotation) = ty
            && self.bind_bits(
                pat,
                &value,
                prpl_syntax::bitwise::IntFormat::declared(annotation, |name| {
                    self.records.get(name)
                }),
            )
        {
            return;
        }
        if let (Pattern::Ident(name), Some(TypeExpr::Array { dims, .. })) = (pat, ty)
            && name != "_"
            && let Some(scope) = self.scopes.last_mut()
        {
            scope.insert_array(name.clone(), value, dims.len());
            if let Some(annotation) = ty {
                scope.container_bits(name, annotation, |key| self.records.get(key));
            }
            return;
        }
        if let Pattern::Ident(name) = pat
            && name != "_"
            && let Some(annotation) = ty
            && let Some(contract) =
                prpl_syntax::record_contract::RecordContract::resolve(annotation, |key| {
                    self.records.get(key)
                })
            && let Some(scope) = self.scopes.last_mut()
        {
            scope.insert_record(name.clone(), value, contract);
        } else {
            self.bind_pattern(pat, value);
            if let (Pattern::Ident(name), Some(annotation)) = (pat, ty)
                && name != "_"
                && let Some(scope) = self.scopes.last_mut()
            {
                scope.container_bits(name, annotation, |key| self.records.get(key));
            }
        }
    }

    fn eval_binding_value(
        &mut self,
        value: &Expr,
        ty: Option<&TypeExpr>,
        line: usize,
    ) -> Result<Value, Control> {
        let Some(te) = ty else {
            return self.eval_expression_value(value);
        };
        if is_any_call(value) {
            return Ok(self.gen_any_for_type(te));
        }
        let Expr::Record {
            fields,
            line: literal_line,
        } = value
        else {
            return self.typed_value(value, te, line);
        };
        let lookup = |n: &str| self.records.get(n);
        let ranges = prpl_syntax::record_ranges::merged_ranges(value, ty, lookup);
        let guards = if ranges.is_empty() {
            prpl_syntax::record_ranges::field_guards(value, ty, lookup)
        } else {
            prpl_syntax::record_ranges::FieldGuards::new()
        };
        let merged = if fields
            .iter()
            .any(|f| matches!(f, RecordFieldInit::Spread(e) if is_any_call(e)))
        {
            self.eval_factory_record(te, fields, &guards, line)?
        } else {
            self.eval_record(fields, *literal_line, &guards, line)?
        };
        if !ranges.is_empty()
            && let Some(message) = merged_range_error(&merged, &ranges, 0, &mut Vec::new())
        {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F005,
                line,
                &message,
            )));
        }
        Ok(merged)
    }

    fn can_tail_call(&self, name: &str, args: &[(bool, Expr)]) -> bool {
        if self.lexical_value(name).is_some() || !args.iter().all(|(is_mut, _)| !is_mut) {
            return false;
        }
        let Some(cands) = self.functions.get(name) else {
            return false;
        };
        let [cand] = cands.as_slice() else {
            return false;
        };
        cand.decorators.is_empty()
            && cand.params.len() == args.len()
            && !cand
                .params
                .iter()
                .any(|p| p.is_mut || p.is_rest || p.default.is_some())
    }

    fn exec_return(&mut self, value: Option<&Expr>, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        if self.tail_call_eligible
            && let Some(Expr::Call {
                callee,
                args,
                line: call_line,
            }) = value
            && let Expr::Ident { name, .. } = callee.as_ref()
            && self.can_tail_call(name, args)
        {
            let mut vals = Vec::with_capacity(args.len());
            for (_, a) in args {
                match self.eval_expr(a) {
                    Ok(v) => vals.push(v),
                    Err(c) => return c,
                }
            }
            return Control::TailCall {
                name: name.clone(),
                args: vals,
                line: *call_line,
            };
        }
        match value {
            Some(e) => match self.eval_expr(e) {
                Ok(v) => Control::Return(v, line),
                Err(c) => c,
            },
            None => Control::Return(Value::Void, line),
        }
    }

    fn exec_assign(&mut self, target: &Expr, op: AssignOp, value: &Expr, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        if let Some(result) = self.collection_update(target, op, value, line) {
            return result;
        }
        let rhs = match self.eval_expr(value) {
            Ok(v) => v,
            Err(c) => return c,
        };
        if let Expr::Index {
            value: base,
            indices,
            ..
        } = target
            && let Expr::Ident { name, .. } = base.as_ref()
            && let [IndexItem::Single(idx_expr)] = indices.as_slice()
        {
            return self.exec_index_assign(name, idx_expr, op, rhs, line);
        }
        if let Expr::Field {
            value: base, field, ..
        } = target
            && let Expr::Ident { name, .. } = base.as_ref()
            && matches!(self.lexical_value(name), Some(Value::Record(_)))
        {
            return self.exec_record_assign(name, field.clone(), op, rhs, line);
        }
        let Expr::Ident { name, .. } = target else {
            return self
                .store_nested(target, op, rhs, line)
                .unwrap_or_else(|c| c);
        };
        self.assign_binding(name, op, rhs, line)
    }

    fn assign_binding(&mut self, name: &str, op: AssignOp, rhs: Value, line: usize) -> Control {
        let next_val = if let Some(bin) = op.binary() {
            let cur = self.lookup(name).unwrap_or(Value::Int(0));
            match apply_binary(bin, &cur, &rhs, line) {
                Ok(v) => v,
                Err(c) => return c,
            }
        } else {
            rhs
        };
        let limits = self
            .lexical_scopes()
            .find(|scope| scope.contains_key(name))
            .and_then(|scope| scope.limits(name))
            .cloned();
        let next_val = match limits {
            Some(limits) => match self.check_range(next_val, &limits, line) {
                Ok(value) => value,
                Err(fault) => return fault,
            },
            None => next_val,
        };
        if let Err(fault) = self.check_store(name, &[], &next_val, line) {
            return fault;
        }
        self.assign_var(name, next_val);
        Control::Next
    }

    pub(super) fn check_range(
        &mut self,
        value: Value,
        limits: &TypeExpr,
        line: usize,
    ) -> Result<Value, Control> {
        let inner = match limits {
            TypeExpr::Optional(_) if matches!(value, Value::Null) => return Ok(value),
            TypeExpr::Optional(inner) => inner,
            _ => limits,
        };
        if let Some(kind) = prpl_syntax::range_guard::Scalar::from_limits(inner)
            && !crate::validate::matches_entry(&value, &kind.entry())
        {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F005,
                line,
                prpl_diag::native::TYPED_VALUE,
            )));
        }
        match self.validate_as(value, limits, "") {
            Value::Err { message, .. } => Err(Control::Fault(VmFault::new(
                prpl_diag::code::F005,
                line,
                message,
            ))),
            checked => Ok(checked),
        }
    }

    fn exec_if(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
        line: usize,
    ) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        let mut is_bindings: Vec<(Pattern, Value)> = Vec::new();
        let matched = if let Expr::Is { expr, target, .. } = cond {
            match self.eval_expr(expr) {
                Ok(val) => self.matches_type(&val, target, &mut is_bindings),
                Err(c) => return c,
            }
        } else {
            match self.eval_expr(cond) {
                Ok(Value::Bool(b)) => b,
                Ok(_) => false,
                Err(c) => return c,
            }
        };

        if matched {
            self.scopes.push(Bindings::default());
            for (pat, val) in is_bindings {
                self.bind_pattern(&pat, val);
            }
            let c = self.exec_block(then_block);
            self.scopes.pop();
            c
        } else if let Some(eb) = else_branch {
            match eb {
                ElseBranch::Block(b) => self.exec_block(b),
                ElseBranch::ElseIf(inner) => self.exec_stmt(inner),
            }
        } else {
            Control::Next
        }
    }

    pub(super) fn eval_for(
        &mut self,
        kind: &ForKind,
        body: &Block,
        line: usize,
    ) -> Result<Value, Control> {
        // Only a loop used as an expression owns a new result list. Suspend
        // a surrounding generator while evaluating an inner comprehension.
        let consumer = self.stream_consumer.take();
        let prev_yield = self.yield_buf.replace(Vec::new());
        let parent_line = std::mem::replace(&mut self.yield_line, line);
        let outcome = self.run_loop(kind, body, line);
        self.yield_line = parent_line;
        let yielded = std::mem::replace(&mut self.yield_buf, prev_yield).unwrap_or_default();
        self.stream_consumer = consumer;
        outcome?;
        if yielded.is_empty() && !prpl_syntax::ast::block_has_yield(body) {
            return Ok(Value::Void);
        }
        let val = Value::List(yielded);
        self.charge_alloc(size_of_value(&val), line)?;
        Ok(val)
    }

    fn run_loop(&mut self, kind: &ForKind, body: &Block, line: usize) -> Result<Value, Control> {
        match kind {
            ForKind::Each { pat, iter, cap } => {
                self.eval_for_each(pat, iter, cap.as_ref(), body, line)
            }
            ForKind::While(cond) => self.eval_for_while(cond, body, line),
            ForKind::Forever => self.eval_for_forever(body, line),
        }
    }

    fn eval_for_each(
        &mut self,
        pat: &Pattern,
        iter: &Expr,
        cap: Option<&CapSpec>,
        body: &Block,
        line: usize,
    ) -> Result<Value, Control> {
        let mut seq = match self.loop_items(iter, line)? {
            super::iteration::LoopInput::Items(items) => items,
            super::iteration::LoopInput::Stream(stream) => {
                return self.eval_for_stream(*stream, pat, body, line);
            }
        };
        if is_range_copy(pat, iter, body)
            && self
                .stream_consumer
                .as_ref()
                .is_none_or(|c| c.for_loop.is_none())
        {
            let count = self
                .stream_consumer
                .as_ref()
                .map_or(seq.size_hint().0, |c| {
                    c.stages.iter().fold(seq.size_hint().0, |acc, s| match s {
                        super::StreamStage::Take { remaining } => acc.min(*remaining),
                        _ => acc,
                    })
                });
            self.check_collection(count, line)?;
        }
        let batch_size = match cap {
            Some(CapSpec::Fixed(n)) if *n > 1 => usize::try_from(*n).unwrap_or(1),
            _ => 1,
        };
        let mut sched = SchedState {
            worker_clocks: vec![0u64; self.cfg.sched_cores.max(1)],
            round_idx: 0,
            trace_cap: self.cfg.trace_sched && cap.is_some(),
        };
        let binding = LoopBinding {
            pat,
            guard: self.inferred_guard(iter).and_then(|g| g.iteration_item()),
        };
        let mut chunk = Vec::new();
        while let Some(first) = seq.next() {
            chunk.clear();
            chunk.push(first);
            chunk.extend(seq.by_ref().take(batch_size - 1));
            let wave = self.run_for_wave(&chunk, &binding, body, batch_size, &mut sched, line);
            if let Some(err) = wave.first_err {
                return Err(err);
            }
            if wave.stopped {
                break;
            }
        }
        Ok(Value::Void)
    }

    fn run_for_wave(
        &mut self,
        chunk: &[Value],
        binding: &LoopBinding<'_>,
        body: &Block,
        batch_size: usize,
        sched: &mut SchedState,
        line: usize,
    ) -> WaveOutcome {
        let mut stopped = false;
        let mut first_err: Option<Control> = None;
        // For cap > 1, a wave's rounds share a memory scope until the wave finishes (S-MEM-19).
        if batch_size > 1 {
            self.push_mem_scope();
        }
        let wave_before_y = self.yield_buf.as_ref().map_or(0, Vec::len);
        for item in chunk {
            let ctrl = match self.run_for_round(item, binding, body, batch_size == 1, sched, line) {
                Ok(ctrl) => ctrl,
                Err(failure) => {
                    first_err.get_or_insert(failure);
                    break;
                }
            };
            match ctrl {
                Control::Next | Control::Skip => {}
                Control::Stop => {
                    stopped = true;
                    break;
                }
                other => {
                    if first_err.is_none() {
                        first_err = Some(other);
                    }
                }
            }
        }
        if batch_size > 1 {
            let kept = if first_err.is_none() {
                self.yielded_bytes_since(wave_before_y)
            } else {
                0
            };
            self.pop_mem_scope(kept);
        }
        WaveOutcome { stopped, first_err }
    }

    fn run_for_round(
        &mut self,
        item: &Value,
        binding: &LoopBinding<'_>,
        body: &Block,
        per_round_mem: bool,
        sched: &mut SchedState,
        line: usize,
    ) -> Result<Control, Control> {
        self.step(line)?;
        self.scopes.push(Bindings::default());
        if per_round_mem {
            self.push_mem_scope();
        }
        let before_y = self.yield_buf.as_ref().map_or(0, Vec::len);
        self.round_sleep_ms = 0;
        self.bind_pattern(binding.pat, item.clone());
        self.retain_guard(binding.pat, binding.guard.clone());
        let ctrl = self.exec_block(body);
        if sched.trace_cap {
            self.trace_sched_round(sched);
        }
        sched.round_idx += 1;
        if per_round_mem {
            let kept = self.yielded_bytes_since(before_y);
            self.pop_mem_scope(kept);
        }
        self.scopes.pop();
        Ok(ctrl)
    }

    fn yielded_bytes_since(&self, start_idx: usize) -> u64 {
        self.yield_buf
            .as_ref()
            .map_or(0, |yb| yb[start_idx..].iter().map(size_deep_value).sum())
    }

    fn trace_sched_round(&mut self, sched: &mut SchedState) {
        let cores = sched.worker_clocks.len();
        let w_idx = if self.cfg.sched_mode == "pinned" {
            sched.round_idx % cores
        } else {
            sched
                .worker_clocks
                .iter()
                .enumerate()
                .min_by_key(|&(_, &t)| t)
                .map_or(0, |(idx, _)| idx)
        };
        let start_ms = sched.worker_clocks[w_idx];
        let end_ms = start_ms + self.round_sleep_ms;
        sched.worker_clocks[w_idx] = end_ms;
        let _ = writeln!(
            self.stderr,
            "round {} on worker {}, {start_ms} to {end_ms} ms",
            sched.round_idx,
            w_idx + 1
        );
    }

    fn exec_loop_iteration(&mut self, body: &Block) -> Control {
        self.push_mem_scope();
        let ctrl = self.exec_block(body);
        self.pop_mem_scope(match &ctrl {
            Control::Return(v, _) => size_deep_value(v),
            _ => 0,
        });
        ctrl
    }

    fn eval_for_while(&mut self, cond: &Expr, body: &Block, line: usize) -> Result<Value, Control> {
        while self.eval_expr(cond)? == Value::Bool(true) {
            self.step(line)?;
            match self.exec_loop_iteration(body) {
                Control::Next | Control::Skip => {}
                Control::Stop => break,
                other => return Err(other),
            }
        }
        Ok(Value::Void)
    }

    fn eval_for_forever(&mut self, body: &Block, line: usize) -> Result<Value, Control> {
        loop {
            self.step(line)?;
            match self.exec_loop_iteration(body) {
                Control::Next | Control::Skip => {}
                Control::Stop => break,
                other => return Err(other),
            }
        }
        Ok(Value::Void)
    }

    pub(super) fn eval_mem_limit(
        &mut self,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Value, Control> {
        let limit_val = args.first().map(|(_, e)| self.eval_expr(e)).transpose()?;
        let limit_bytes = match limit_val {
            Some(Value::Int(n)) => u64::try_from(n).ok(),
            Some(Value::Text(s) | Value::JsonText(s)) => prpl_stdlib::parse_mem_size_str(&s),
            _ => None,
        }
        .unwrap_or(prpl_constants::memory::DEFAULT_BUDGET);
        let eff_limit = self
            .cfg
            .global_mem_budget
            .map_or(limit_bytes, |gb| limit_bytes.min(gb));
        let Some((_, body_expr)) = args.get(1) else {
            return Ok(Value::Void);
        };
        let closure = self.eval_expr(body_expr)?;
        self.boundaries.push(MemBoundary::new(eff_limit));
        self.push_mem_scope();
        self.begin_handles();
        let res = self.invoke_value(closure, Vec::new(), line);
        self.finish_handles(res.is_ok());
        let kept = match &res {
            Ok(v) => size_deep_value(v),
            _ => 0,
        };
        self.pop_mem_scope(kept);
        self.boundaries.pop();
        match res {
            Ok(v) | Err(Control::MemFull(v) | Control::Return(v @ Value::Err { .. }, _)) => Ok(v),
            Err(other) => Err(other),
        }
    }

    pub(super) fn eval_gpu_dispatch(
        &mut self,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Value, Control> {
        let fault = |message| Control::Fault(VmFault::new(prpl_diag::code::F002, line, message));
        let Some(((_, expr), kernel)) = args.split_first() else {
            return Err(fault(prpl_diag::native::GPU_INVALID_PROVIDER));
        };
        let (Value::Text(requested) | Value::JsonText(requested)) = self.eval_expr(expr)? else {
            return Err(fault(prpl_diag::native::GPU_INVALID_PROVIDER));
        };
        let reason = match requested.as_str() {
            "auto" => prpl_diag::native::GPU_NO_PROVIDER,
            "cpu" => "",
            "cuda" | "hip" | "vulkan" | "webgpu" => {
                return Err(fault(prpl_diag::native::GPU_EXPLICIT_UNAVAILABLE));
            }
            _ => return Err(fault(prpl_diag::native::GPU_INVALID_PROVIDER)),
        };
        let count = self.eval_gpu_run(kernel, line)?;
        Ok(Value::Record(
            [
                ("requested".to_owned(), Value::Text(requested)),
                ("provider".to_owned(), Value::Text("cpu".to_owned())),
                ("reason".to_owned(), Value::Text(reason.to_owned())),
                ("count".to_owned(), Value::Int(count)),
            ]
            .into_iter()
            .collect(),
        ))
    }

    pub(super) fn eval_gpu_run(
        &mut self,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<i64, Control> {
        let Some((
            _,
            Expr::Ident {
                name: kernel_name, ..
            },
        )) = args.first()
        else {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::E022,
                line,
                prpl_diag::runtime::GPU_KERNEL_NAME,
            )));
        };
        let Some(fd) = self
            .functions
            .get(kernel_name)
            .and_then(|v| v.first())
            .cloned()
        else {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::E022,
                line,
                prpl_diag::runtime::unknown_gpu_kernel(kernel_name),
            )));
        };
        if !fd.decorators.iter().any(|d| d.name == "gpu") {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::E022,
                line,
                prpl_diag::runtime::missing_gpu_annotation(kernel_name),
            )));
        }
        let Some((_, count_expr)) = args.get(1) else {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F002,
                line,
                prpl_diag::runtime::MISSING_GPU_COUNT,
            )));
        };
        let n = match self.eval_expr(count_expr)? {
            Value::Int(k) if k >= 0 => k,
            _ => {
                return Err(Control::Fault(VmFault::new(
                    prpl_diag::code::F002,
                    line,
                    prpl_diag::runtime::INVALID_GPU_COUNT,
                )));
            }
        };
        let mut extra_vals = Vec::new();
        let mut extra_idents = Vec::new();
        for (_, expr) in args.iter().skip(2) {
            extra_vals.push(self.eval_expr(expr)?);
            extra_idents.push(match expr {
                Expr::Ident { name, .. } => Some(name.clone()),
                _ => None,
            });
        }
        for i in 0..n {
            let mut call_args = Vec::with_capacity(1 + extra_vals.len());
            let mut call_idents = Vec::with_capacity(1 + extra_idents.len());
            call_args.push(Value::Int(i));
            call_idents.push(None);
            for (v, id) in extra_vals.iter().zip(extra_idents.iter()) {
                let live_v = id
                    .as_deref()
                    .and_then(|name| self.lookup(name))
                    .unwrap_or_else(|| v.clone());
                call_args.push(live_v);
                call_idents.push(id.clone());
            }
            let _ = self.invoke_fn_with_mut(&fd, &call_args, &call_idents, line)?;
        }
        Ok(n)
    }

    pub(super) fn compute_sizeof(&self, tname: &str) -> i64 {
        let Some(td) = self.records.get(tname) else {
            return type_prim_size_align(tname).0;
        };
        let TypeExpr::Record(fields) = &td.ty else {
            return 8;
        };
        let packed = td.decorators.iter().any(|d| d.name == "pack");
        let mut offset = 0i64;
        let mut max_align = 1i64;
        for f in fields {
            let (sz, al) = self.type_expr_size_align(&f.ty);
            let eff_al = if packed { 1 } else { al };
            max_align = max_align.max(eff_al);
            offset = align_up(offset, eff_al) + sz;
        }
        align_up(offset, max_align)
    }

    pub(super) fn compute_offsetof(&self, tname: &str, fname: &str) -> i64 {
        let Some(td) = self.records.get(tname) else {
            return 0;
        };
        let TypeExpr::Record(fields) = &td.ty else {
            return 0;
        };
        let packed = td.decorators.iter().any(|d| d.name == "pack");
        let mut offset = 0i64;
        for f in fields {
            let (sz, al) = self.type_expr_size_align(&f.ty);
            let eff_al = if packed { 1 } else { al };
            offset = align_up(offset, eff_al);
            if f.name == fname {
                return offset;
            }
            offset += sz;
        }
        0
    }

    fn type_expr_size_align(&self, ty: &TypeExpr) -> (i64, i64) {
        match ty {
            TypeExpr::Named { path, .. } => {
                let name = path.last().map_or("", String::as_str);
                if self.records.contains_key(name) {
                    (self.compute_sizeof(name), 8)
                } else {
                    type_prim_size_align(name)
                }
            }
            _ => (8, 8),
        }
    }
}

struct LoopBinding<'a> {
    pat: &'a Pattern,
    guard: Option<Guard>,
}

struct SchedState {
    worker_clocks: Vec<u64>,
    round_idx: usize,
    trace_cap: bool,
}

struct WaveOutcome {
    stopped: bool,
    first_err: Option<Control>,
}

const fn align_up(offset: i64, align: i64) -> i64 {
    if align <= 1 {
        offset
    } else {
        let rem = offset % align;
        if rem == 0 {
            offset
        } else {
            offset + (align - rem)
        }
    }
}

fn type_prim_size_align(name: &str) -> (i64, i64) {
    match name {
        "u8" | "i8" | "bool" => (1, 1),
        "u16" | "i16" => (2, 2),
        "u32" | "i32" | "f32" => (4, 4),
        _ => (8, 8),
    }
}

fn merged_range_error(
    value: &Value,
    rules: &[prpl_syntax::record_ranges::MergedRange],
    id: usize,
    path: &mut Vec<String>,
) -> Option<String> {
    use prpl_syntax::record_ranges::MergedRange;
    match &rules[id] {
        MergedRange::Integer { lo, hi, detail } => {
            (!matches!(value, Value::Int(n) if (lo..=hi).contains(&n)))
                .then(|| prpl_diag::range::field_failure(path, detail))
        }
        MergedRange::Record(fields) => {
            let Value::Record(record) = value else {
                return Some(prpl_diag::range::field_failure(
                    path,
                    prpl_diag::native::EXPECTED_RECORD,
                ));
            };
            for field in fields {
                let item = record.get(&field.name);
                if item.is_none() && field.allow_absent
                    || field.optional && matches!(item, Some(Value::Null))
                {
                    continue;
                }
                path.push(field.name.clone());
                let error =
                    merged_range_error(item.unwrap_or(&Value::Null), rules, field.target, path);
                path.pop();
                if error.is_some() {
                    return error;
                }
            }
            None
        }
    }
}
