//! Statement execution, loops (`for`/`cap`), `mem.limit`, `gpu.run`, and layout introspection.

use super::ops::apply_binary;
use super::pattern::{is_any_call, match_is_target};
use super::{Control, Vm};
use crate::value::{Value, VmFault, show_value, size_deep_value, size_of_value};
use prpl_stdlib::MemBoundary;
use prpl_syntax::ast::{
    AssignOp, BinOp, Block, CapSpec, ElseBranch, Expr, ForKind, IndexItem, Pattern,
    RecordFieldInit, Stmt, TypeExpr,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;

impl Vm<'_> {
    pub(super) fn exec_block(&mut self, block: &Block) -> Control {
        self.scopes.push(BTreeMap::new());
        let mut defers: Vec<Expr> = Vec::new();
        let mut exit_ctrl = Control::Next;

        for stmt in &block.stmts {
            if let Stmt::Defer { expr, .. } = stmt {
                defers.push(expr.clone());
                continue;
            }
            let c = self.exec_stmt(stmt);
            if !matches!(c, Control::Next) {
                exit_ctrl = c;
                break;
            }
        }

        // LIFO defer unwinding on every block exit (`S-CTL-10`).
        for expr in defers.into_iter().rev() {
            let _ = self.eval_expr(&expr);
        }
        self.scopes.pop();
        exit_ctrl
    }

    pub(crate) fn exec_stmt(&mut self, stmt: &Stmt) -> Control {
        if self.in_fn_depth > 0 && !self.current_file.is_empty() {
            self.covered_lines
                .insert((self.current_file.clone(), stmt_line(stmt)));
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
                let msg = message
                    .as_ref()
                    .and_then(|e| self.eval_expr(e).ok())
                    .map(|v| show_value(&v));
                Control::Exit(msg)
            }
            Stmt::Skip { .. } => Control::Skip,
            Stmt::Stop { .. } => Control::Stop,
            Stmt::Expr { expr, line } => {
                if let Err(c) = self.step(*line) {
                    return c;
                }
                match self.eval_expr(expr) {
                    Ok(_) => Control::Next,
                    Err(c) => c,
                }
            }
            Stmt::Defer { .. } => Control::Next,
        }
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
        let eval_res = if let Some(te) = ty {
            if is_any_call(value) {
                Ok(self.gen_any_for_type(te))
            } else if let Expr::Record { fields, .. } = value
                && fields
                    .iter()
                    .any(|f| matches!(f, RecordFieldInit::Spread(e) if is_any_call(e)))
            {
                self.eval_factory_record(te, fields)
            } else {
                self.eval_expr(value)
            }
        } else {
            self.eval_expr(value)
        };
        let mut v = match eval_res {
            Ok(val) => val,
            Err(c) => return c,
        };
        if let (Value::Record(map), Some(TypeExpr::Named { path, .. })) = (&v, ty)
            && let Some(tname) = path.last()
        {
            v = self.apply_record_defaults(map.clone(), tname);
        }
        if let Some(lim @ TypeExpr::Limits { .. }) = ty {
            let checked = self.validate_as(v.clone(), lim, "");
            if let Value::Err { message, .. } = checked {
                return Control::Fault(VmFault::new("F005", line, message));
            }
            v = checked;
        }
        self.bind_pattern(pat, v);
        Control::Next
    }

    fn exec_return(&mut self, value: Option<&Expr>, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        match value {
            Some(e) => match self.eval_expr(e) {
                Ok(v) => Control::Return(v),
                Err(c) => c,
            },
            None => Control::Return(Value::Void),
        }
    }

    fn exec_assign(&mut self, target: &Expr, op: AssignOp, value: &Expr, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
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
            && let Some(IndexItem::Single(idx_expr)) = indices.first()
        {
            return self.exec_index_assign(name, idx_expr, rhs, line);
        }
        if let Expr::Field {
            value: base, field, ..
        } = target
            && let Expr::Ident { name, .. } = base.as_ref()
            && let Some(Value::Record(mut map)) = self.lookup(name)
        {
            map.insert(field.clone(), rhs);
            self.assign_var(name, Value::Record(map));
            return Control::Next;
        }
        let Expr::Ident { name, .. } = target else {
            return Control::Next;
        };
        let next_val = if op == AssignOp::Set {
            rhs
        } else {
            let cur = self.lookup(name).unwrap_or(Value::Int(0));
            let bin = match op {
                AssignOp::Add => BinOp::Add,
                AssignOp::Sub => BinOp::Sub,
                AssignOp::Mul => BinOp::Mul,
                AssignOp::Div => BinOp::Div,
                AssignOp::Set => unreachable!(),
            };
            match apply_binary(bin, &cur, &rhs, line) {
                Ok(v) => v,
                Err(c) => return c,
            }
        };
        self.assign_var(name, next_val);
        Control::Next
    }

    fn exec_index_assign(
        &mut self,
        name: &str,
        idx_expr: &Expr,
        rhs: Value,
        line: usize,
    ) -> Control {
        let idx_val = match self.eval_expr(idx_expr) {
            Ok(Value::Int(i)) => i,
            Ok(_) => return Control::Fault(VmFault::new("F003", line, "index must be int")),
            Err(c) => return c,
        };
        let Some(Value::List(mut xs)) = self.lookup(name) else {
            return Control::Next;
        };
        let len = i64::try_from(xs.len()).unwrap_or(0);
        let actual = if idx_val < 0 { len + idx_val } else { idx_val };
        let Ok(u_idx) = usize::try_from(actual) else {
            return Control::Fault(VmFault::new("F003", line, "index out of bounds"));
        };
        if u_idx >= xs.len() {
            return Control::Fault(VmFault::new("F003", line, "index out of bounds"));
        }
        xs[u_idx] = rhs;
        self.assign_var(name, Value::List(xs));
        Control::Next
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
                Ok(val) => match_is_target(&val, target, &mut is_bindings),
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
            self.scopes.push(BTreeMap::new());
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
        let raw_iter = self.eval_expr(iter)?;
        if let Value::Stream(op) = raw_iter {
            return self.eval_for_stream(*op, pat, body, line);
        }
        let seq = match raw_iter {
            Value::List(xs) => xs,
            Value::Text(s) => s.chars().map(|c| Value::Text(c.to_string())).collect(),
            _ => Vec::new(),
        };
        let prev_yield = self.yield_buf.replace(Vec::new());
        let batch_size = match cap {
            Some(CapSpec::Fixed(n)) if *n > 1 => usize::try_from(*n).unwrap_or(1),
            _ => 1,
        };
        let mut sched = SchedState {
            worker_clocks: vec![0u64; self.cfg.sched_cores.max(1)],
            round_idx: 0,
            trace_cap: self.cfg.trace_sched && cap.is_some(),
        };
        for chunk in seq.chunks(batch_size) {
            let outcome = self.run_for_wave(chunk, pat, body, batch_size, &mut sched, line)?;
            if let Some(err) = outcome.first_err {
                self.yield_buf = prev_yield;
                return Err(err);
            }
            if outcome.stopped {
                break;
            }
        }
        let yielded = self.yield_buf.take().unwrap_or_default();
        self.yield_buf = prev_yield;
        if yielded.is_empty() {
            Ok(Value::Void)
        } else {
            let val = Value::List(yielded);
            self.charge_alloc(size_of_value(&val), line)?;
            Ok(val)
        }
    }

    fn run_for_wave(
        &mut self,
        chunk: &[Value],
        pat: &Pattern,
        body: &Block,
        batch_size: usize,
        sched: &mut SchedState,
        line: usize,
    ) -> Result<WaveOutcome, Control> {
        let mut stopped = false;
        let mut first_err: Option<Control> = None;
        // For cap > 1, a wave's rounds share a memory scope until the wave finishes (S-MEM-19).
        if batch_size > 1 {
            self.push_mem_scope();
        }
        let wave_before_y = self.yield_buf.as_ref().map_or(0, Vec::len);
        for item in chunk {
            let ctrl = self.run_for_round(item, pat, body, batch_size == 1, sched, line)?;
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
            let kept = self.yielded_bytes_since(wave_before_y);
            self.pop_mem_scope(kept);
        }
        Ok(WaveOutcome { stopped, first_err })
    }

    fn run_for_round(
        &mut self,
        item: &Value,
        pat: &Pattern,
        body: &Block,
        per_round_mem: bool,
        sched: &mut SchedState,
        line: usize,
    ) -> Result<Control, Control> {
        self.step(line)?;
        self.scopes.push(BTreeMap::new());
        if per_round_mem {
            self.push_mem_scope();
        }
        let before_y = self.yield_buf.as_ref().map_or(0, Vec::len);
        self.round_sleep_ms = 0;
        self.bind_pattern(pat, item.clone());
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

    fn eval_for_while(&mut self, cond: &Expr, body: &Block, line: usize) -> Result<Value, Control> {
        while self.eval_expr(cond)? == Value::Bool(true) {
            self.step(line)?;
            match self.exec_block(body) {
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
            match self.exec_block(body) {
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
        let limit_val = args
            .first()
            .map(|(_, e)| self.eval_expr(e))
            .transpose()?
            .unwrap_or(Value::Int(65_536));
        let limit_bytes = match limit_val {
            Value::Int(n) => u64::try_from(n).unwrap_or(65_536),
            Value::Text(s) => prpl_stdlib::parse_mem_size_str(&s).unwrap_or(65_536),
            _ => 65_536,
        };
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
        let res = self.invoke_value(closure, Vec::new(), line);
        let kept = match &res {
            Ok(v) => size_deep_value(v),
            _ => 0,
        };
        self.pop_mem_scope(kept);
        self.boundaries.pop();
        match res {
            Ok(v) | Err(Control::MemFull(v) | Control::Return(v @ Value::Err { .. })) => Ok(v),
            Err(other) => Err(other),
        }
    }

    pub(super) fn eval_gpu_run(
        &mut self,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Value, Control> {
        let Some((
            _,
            Expr::Ident {
                name: kernel_name, ..
            },
        )) = args.first()
        else {
            return Err(Control::Fault(VmFault::new(
                "E022",
                line,
                "gpu.run expects a @gpu kernel function name",
            )));
        };
        let Some(fd) = self
            .functions
            .get(kernel_name)
            .and_then(|v| v.first())
            .cloned()
        else {
            return Err(Control::Fault(VmFault::new(
                "E022",
                line,
                format!("gpu.run unknown kernel '{kernel_name}'"),
            )));
        };
        if !fd.decorators.iter().any(|d| d.name == "gpu") {
            return Err(Control::Fault(VmFault::new(
                "E022",
                line,
                format!("gpu.run needs a function marked @gpu (got '{kernel_name}')"),
            )));
        }
        let Some((_, count_expr)) = args.get(1) else {
            return Err(Control::Fault(VmFault::new(
                "F002",
                line,
                "gpu.run requires a count argument",
            )));
        };
        let n = match self.eval_expr(count_expr)? {
            Value::Int(k) if k >= 0 => k,
            _ => {
                return Err(Control::Fault(VmFault::new(
                    "F002",
                    line,
                    "gpu.run count must be a non-negative int",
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
        Ok(Value::Void)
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

struct SchedState {
    worker_clocks: Vec<u64>,
    round_idx: usize,
    trace_cap: bool,
}

struct WaveOutcome {
    stopped: bool,
    first_err: Option<Control>,
}

const fn stmt_line(stmt: &Stmt) -> usize {
    match stmt {
        Stmt::Let { line, .. }
        | Stmt::Assign { line, .. }
        | Stmt::If { line, .. }
        | Stmt::Return { line, .. }
        | Stmt::Yield { line, .. }
        | Stmt::Skip { line }
        | Stmt::Stop { line }
        | Stmt::Defer { line, .. }
        | Stmt::Exit { line, .. }
        | Stmt::Expr { line, .. } => *line,
    }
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
