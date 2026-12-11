//! Core Tier-0 PRPL AST evaluator (`Task 5.4`):
//! lexical scopes, `defer` LIFO unwind, `or`, `is`, `for`/`cap`, generators,
//! `as` validation, `Ring<T>`, `Board<T>`, `mem.limit`, `std/probe`, and `F001`–`F009`.

use crate::value::{StreamOp, Value, VmFault, show_value};
use prpl_stdlib::{MemBoundary, MvccBoard, ProbeCounter, RingBuf, text, unicode_scalar_len};
use prpl_syntax::ast::{
    AssignOp, BinOp, Block, ElseBranch, Expr, FnDecl, ForKind, IndexItem, IsTarget, Item,
    LambdaBody, ListPatItem, OrAction, Pattern, Program, RecPatField, RecordFieldInit, Stmt,
    StrPart, TypeDecl, UnaryOp,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Execution configuration for the Tier-0 reference VM.
#[derive(Debug, Clone)]
pub struct VmConfig {
    /// Base directory used to resolve relative `read("...")` paths.
    pub base_dir: PathBuf,
    /// Maximum VM evaluation steps before faulting with `F006`.
    pub max_steps: u64,
    /// Optional global memory budget in bytes (`F008` outside `mem.limit`).
    pub global_mem_budget: Option<u64>,
    /// Environment variable overrides for deterministic testing.
    pub env_vars: BTreeMap<String, String>,
    /// True when executing inside a `@unit` test (forbids real FS/net IO with `F007`).
    pub forbid_io: bool,
}

impl Default for VmConfig {
    fn default() -> Self {
        Self {
            base_dir: PathBuf::from("."),
            max_steps: 1_000_000,
            global_mem_budget: None,
            env_vars: BTreeMap::new(),
            forbid_io: false,
        }
    }
}

/// Complete output of running a PRPL program on `prpl-vm`.
#[derive(Debug, Clone)]
pub struct VmOutcome {
    /// Captured standard output.
    pub stdout: String,
    /// Deterministic exit code (`0` ok, `1` `exit`, `2` fault `F001`–`F009`).
    pub exit_code: i32,
    /// Optional exit message from `exit "msg"`.
    pub exit_message: Option<String>,
    /// Optional runtime fault (`F001`–`F009`).
    pub fault: Option<VmFault>,
    /// Exact `std/probe` step and byte telemetry.
    pub probe: ProbeCounter,
}

#[derive(Debug)]
pub(crate) enum Control {
    Next,
    Return(Value),
    Skip,
    Stop,
    StopGenerator,
    Exit(Option<String>),
    Fault(VmFault),
}

pub(crate) enum StreamStage {
    Filter { pred: Value, line: usize },
    Map { func: Value, line: usize },
}

pub(crate) struct StreamConsumer {
    pub(crate) stages: Vec<StreamStage>,
    pub(crate) limit: Option<usize>,
    pub(crate) out: Vec<Value>,
}

pub(crate) struct Vm<'a> {
    pub(crate) cfg: &'a VmConfig,
    pub(crate) functions: BTreeMap<String, Vec<FnDecl>>,
    pub(crate) records: BTreeMap<String, TypeDecl>,
    pub(crate) enums: BTreeMap<String, Vec<String>>,
    pub(crate) scopes: Vec<BTreeMap<String, Value>>,
    pub(crate) yield_buf: Option<Vec<Value>>,
    pub(crate) stream_consumer: Option<StreamConsumer>,
    pub(crate) rings: Vec<RingBuf<Value>>,
    pub(crate) boards: Vec<MvccBoard<Value>>,
    pub(crate) stdout: String,
    pub(crate) probe: ProbeCounter,
    pub(crate) boundaries: Vec<MemBoundary>,
}

/// Execute a parsed PRPL [`Program`] on the Rust Tier-0 VM.
pub fn run_program(program: &Program, cfg: &VmConfig) -> VmOutcome {
    let mut vm = Vm::new(cfg);
    vm.register_decls(program);

    for item in &program.items {
        let ctrl = match item {
            Item::Stmt(s) => vm.exec_stmt(s),
            Item::Export { item: inner, .. } => {
                if let Item::Stmt(s) = inner.as_ref() {
                    vm.exec_stmt(s)
                } else {
                    Control::Next
                }
            }
            _ => Control::Next,
        };
        if let Some(outcome) = vm.finish_if_terminated(ctrl) {
            return outcome;
        }
    }

    if let Some(mains) = vm.functions.get("main").cloned()
        && let Some(main_fn) = mains.first()
    {
        match vm.invoke_fn(main_fn, &[], main_fn.line) {
            Err(Control::Exit(msg)) => return vm.exit_outcome(msg),
            Err(Control::Fault(f)) => return vm.fault_outcome(f),
            Ok(_) | Err(_) => {}
        }
    }

    VmOutcome {
        stdout: vm.stdout,
        exit_code: 0,
        exit_message: None,
        fault: None,
        probe: vm.probe,
    }
}

impl<'a> Vm<'a> {
    fn new(cfg: &'a VmConfig) -> Self {
        Self {
            cfg,
            functions: BTreeMap::new(),
            records: BTreeMap::new(),
            enums: BTreeMap::new(),
            scopes: vec![BTreeMap::new()],
            yield_buf: None,
            stream_consumer: None,
            rings: Vec::new(),
            boards: Vec::new(),
            stdout: String::new(),
            probe: ProbeCounter::default(),
            boundaries: Vec::new(),
        }
    }

    fn exit_outcome(&self, msg: Option<String>) -> VmOutcome {
        VmOutcome {
            stdout: self.stdout.clone(),
            exit_code: 1,
            exit_message: msg,
            fault: None,
            probe: self.probe.clone(),
        }
    }

    fn fault_outcome(&self, f: VmFault) -> VmOutcome {
        VmOutcome {
            stdout: self.stdout.clone(),
            exit_code: 2,
            exit_message: None,
            fault: Some(f),
            probe: self.probe.clone(),
        }
    }

    fn finish_if_terminated(&self, ctrl: Control) -> Option<VmOutcome> {
        match ctrl {
            Control::Exit(msg) => Some(self.exit_outcome(msg)),
            Control::Fault(f) => Some(self.fault_outcome(f)),
            _ => None,
        }
    }

    fn register_decls(&mut self, program: &Program) {
        for item in &program.items {
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            match inner {
                Item::FnDecl(fd) => {
                    self.functions
                        .entry(fd.name.clone())
                        .or_default()
                        .push(fd.clone());
                }
                Item::TypeDecl(td) => {
                    self.records.insert(td.name.clone(), td.clone());
                }
                Item::EnumDecl(ed) => {
                    self.enums.insert(
                        ed.name.clone(),
                        ed.variants.iter().map(|v| v.name.clone()).collect(),
                    );
                }
                _ => {}
            }
        }
    }

    fn step(&mut self, line: usize) -> Result<(), Control> {
        self.probe.add_steps(1);
        if self.probe.steps > self.cfg.max_steps {
            return Err(Control::Fault(VmFault::new(
                "F006",
                line,
                "step limit exceeded",
            )));
        }
        Ok(())
    }

    fn charge_alloc(&mut self, bytes: u64, line: usize) -> Result<(), Control> {
        self.probe.add_bytes(bytes);
        for b in self.boundaries.iter_mut().rev() {
            if let Err((needed, limit)) = b.try_alloc(bytes) {
                let mut fields = BTreeMap::new();
                fields.insert(
                    "needed".to_owned(),
                    Value::Int(i64::try_from(needed).unwrap_or(i64::MAX)),
                );
                fields.insert(
                    "limit".to_owned(),
                    Value::Int(i64::try_from(limit).unwrap_or(i64::MAX)),
                );
                return Err(Control::Return(Value::Err {
                    kind: "MemoryError".to_owned(),
                    message: format!("MemoryError.Full(needed={needed}, limit={limit})"),
                    fields,
                }));
            }
        }
        if let Some(budget) = self.cfg.global_mem_budget
            && self.probe.bytes > budget
        {
            return Err(Control::Fault(VmFault::new(
                "F008",
                line,
                "memory budget exceeded outside mem.limit",
            )));
        }
        Ok(())
    }

    fn exec_block(&mut self, block: &Block) -> Control {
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

    fn exec_stmt(&mut self, stmt: &Stmt) -> Control {
        match stmt {
            Stmt::Let {
                pat, value, line, ..
            } => {
                if let Err(c) = self.step(*line) {
                    return c;
                }
                match self.eval_expr(value) {
                    Ok(v) => {
                        self.bind_pattern(pat, v);
                        Control::Next
                    }
                    Err(c) => c,
                }
            }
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
            Stmt::Return { value, line } => {
                if let Err(c) = self.step(*line) {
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

    fn exec_assign(&mut self, target: &Expr, op: AssignOp, value: &Expr, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        let rhs = match self.eval_expr(value) {
            Ok(v) => v,
            Err(c) => return c,
        };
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

    pub(crate) fn eval_expr(&mut self, expr: &Expr) -> Result<Value, Control> {
        match expr {
            Expr::Int { value, .. } => Ok(Value::Int(*value)),
            Expr::Float { value, unit, .. } => Ok(make_float_value(*value, unit.as_deref())),
            Expr::Bool { value, .. } => Ok(Value::Bool(*value)),
            Expr::Null { .. } => Ok(Value::Null),
            Expr::Ident { name, .. } => Ok(self.lookup(name).unwrap_or(Value::Null)),
            Expr::Str { parts, line, .. } => self.eval_str(parts, *line),
            Expr::List { items, line } => self.eval_list(items, *line),
            Expr::Record { fields, line } => self.eval_record(fields, *line),
            Expr::Unary { op, expr, line } => self.eval_unary(*op, expr, *line),
            Expr::Binary {
                op,
                left,
                right,
                line,
            } => self.eval_binary(*op, left, right, *line),
            Expr::Range { start, end, .. } => self.eval_range(start, end),
            Expr::Field { value, field, .. } => self.eval_field(value, field),
            Expr::Index {
                value,
                indices,
                line,
            } => self.eval_index(value, indices, *line),
            Expr::As { expr, ty, .. } => {
                let v = self.eval_expr(expr)?;
                Ok(self.validate_as(v, ty, ""))
            }
            Expr::Or { left, action, .. } => self.eval_or(left, action),
            Expr::Is { expr, target, .. } => {
                let v = self.eval_expr(expr)?;
                let mut dummy = Vec::new();
                Ok(Value::Bool(match_is_target(&v, target, &mut dummy)))
            }
            Expr::Pipe { left, right, line } => self.eval_pipe(left, right, *line),
            Expr::Call { callee, args, line } => self.eval_call(callee, args, *line),
            Expr::Lambda { params, body, .. } => Ok(self.make_closure(params, body)),
            Expr::For { kind, body, line } => self.eval_for(kind, body, *line),
        }
    }

    fn eval_str(&mut self, parts: &[StrPart], line: usize) -> Result<Value, Control> {
        let mut out = String::new();
        for p in parts {
            match p {
                StrPart::Literal(s) => out.push_str(s),
                StrPart::Interp(e) => out.push_str(&show_value(&self.eval_expr(e)?)),
            }
        }
        self.charge_alloc(out.len() as u64, line)?;
        Ok(Value::Text(out))
    }

    fn eval_list(&mut self, items: &[(bool, Expr)], line: usize) -> Result<Value, Control> {
        let mut out = Vec::new();
        for (spread, item) in items {
            let v = self.eval_expr(item)?;
            if *spread && let Value::List(sub) = v {
                out.extend(sub);
            } else {
                out.push(v);
            }
        }
        self.charge_alloc((out.len() as u64) * 8, line)?;
        Ok(Value::List(out))
    }

    fn eval_record(&mut self, fields: &[RecordFieldInit], line: usize) -> Result<Value, Control> {
        let mut map = BTreeMap::new();
        for f in fields {
            match f {
                RecordFieldInit::Field { name, value } => {
                    map.insert(name.clone(), self.eval_expr(value)?);
                }
                RecordFieldInit::Spread(e) => {
                    if let Value::Record(sub) = self.eval_expr(e)? {
                        map.extend(sub);
                    }
                }
            }
        }
        self.charge_alloc((map.len() as u64) * 16, line)?;
        Ok(Value::Record(map))
    }

    fn eval_unary(&mut self, op: UnaryOp, expr: &Expr, line: usize) -> Result<Value, Control> {
        let v = self.eval_expr(expr)?;
        match (op, v) {
            (UnaryOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            (UnaryOp::Neg, Value::Int(n)) => n
                .checked_neg()
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
            (UnaryOp::Neg, Value::Float(f)) => Ok(Value::Float(-f)),
            (UnaryOp::Neg, Value::Quantity(f, dims)) => Ok(Value::Quantity(-f, dims)),
            (_, other) => Ok(other),
        }
    }

    fn eval_range(&mut self, start: &Expr, end: &Expr) -> Result<Value, Control> {
        let Value::Int(lo) = self.eval_expr(start)? else {
            return Ok(Value::List(Vec::new()));
        };
        let Value::Int(hi) = self.eval_expr(end)? else {
            return Ok(Value::List(Vec::new()));
        };
        Ok(Value::List((lo..hi).map(Value::Int).collect()))
    }

    fn eval_field(&mut self, value: &Expr, field: &str) -> Result<Value, Control> {
        if let Expr::Ident { name, .. } = value
            && self.enums.contains_key(name)
        {
            return Ok(Value::Enum {
                enum_name: name.clone(),
                variant: field.to_owned(),
                fields: Vec::new(),
            });
        }
        match self.eval_expr(value)? {
            Value::Record(map) | Value::Err { fields: map, .. } => {
                Ok(map.get(field).cloned().unwrap_or(Value::Null))
            }
            _ => Ok(Value::Null),
        }
    }

    fn eval_pipe(&mut self, left: &Expr, right: &Expr, line: usize) -> Result<Value, Control> {
        let lhs = self.eval_expr(left)?;
        if let Expr::Call { callee, args, .. } = right {
            let mut eval_args = vec![lhs];
            for (_, a) in args {
                eval_args.push(self.eval_expr(a)?);
            }
            self.eval_call_values(callee, eval_args, line)
        } else {
            self.eval_call_values(right, vec![lhs], line)
        }
    }

    fn eval_call(
        &mut self,
        callee: &Expr,
        args: &[(bool, Expr)],
        line: usize,
    ) -> Result<Value, Control> {
        if let Expr::Field { value, field, .. } = callee
            && let Expr::Ident { name, .. } = value.as_ref()
            && name == "mem"
            && field == "limit"
        {
            return self.eval_mem_limit(args, line);
        }
        let mut eval_args = Vec::new();
        for (spread, a) in args {
            let v = self.eval_expr(a)?;
            if *spread && let Value::List(sub) = v {
                eval_args.extend(sub);
            } else {
                eval_args.push(v);
            }
        }
        self.eval_call_values(callee, eval_args, line)
    }

    fn make_closure(
        &self,
        params: &[(Pattern, Option<prpl_syntax::ast::TypeExpr>)],
        body: &LambdaBody,
    ) -> Value {
        let mut env = BTreeMap::new();
        for s in &self.scopes {
            env.extend(s.clone());
        }
        Value::Closure {
            params: params.iter().map(|(p, _)| p.clone()).collect(),
            body: body.clone(),
            env,
        }
    }

    fn eval_binary(
        &mut self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        line: usize,
    ) -> Result<Value, Control> {
        if op == BinOp::And {
            let lv = self.eval_expr(left)?;
            return if lv == Value::Bool(false) {
                Ok(Value::Bool(false))
            } else {
                self.eval_expr(right)
            };
        }
        if op == BinOp::Or {
            let lv = self.eval_expr(left)?;
            return if lv == Value::Bool(true) {
                Ok(Value::Bool(true))
            } else {
                self.eval_expr(right)
            };
        }
        let lv = self.eval_expr(left)?;
        let rv = self.eval_expr(right)?;
        apply_binary(op, &lv, &rv, line)
    }

    fn eval_index(
        &mut self,
        value: &Expr,
        indices: &[IndexItem],
        line: usize,
    ) -> Result<Value, Control> {
        let base = self.eval_expr(value)?;
        let Some(first) = indices.first() else {
            return Ok(Value::Null);
        };
        match (base, first) {
            (Value::List(xs), IndexItem::Single(idx_expr)) => {
                let Value::Int(i) = self.eval_expr(idx_expr)? else {
                    return Err(Control::Fault(VmFault::new(
                        "F003",
                        line,
                        "index must be int",
                    )));
                };
                let u = usize::try_from(i).map_err(|_| {
                    Control::Fault(VmFault::new("F003", line, "index out of bounds"))
                })?;
                xs.get(u).cloned().ok_or_else(|| {
                    Control::Fault(VmFault::new("F003", line, "index out of bounds"))
                })
            }
            (Value::List(xs), IndexItem::Slice { start, end }) => {
                let lo = match start {
                    Some(e) => match self.eval_expr(e)? {
                        Value::Int(i) => usize::try_from(i).unwrap_or(0),
                        _ => 0,
                    },
                    None => 0,
                };
                let hi = match end {
                    Some(e) => match self.eval_expr(e)? {
                        Value::Int(i) => usize::try_from(i).unwrap_or(xs.len()),
                        _ => xs.len(),
                    },
                    None => xs.len(),
                };
                Ok(Value::List(xs[lo.min(xs.len())..hi.min(xs.len())].to_vec()))
            }
            (Value::Text(s), IndexItem::Slice { start, end }) => {
                let len = unicode_scalar_len(&s);
                let lo = match start {
                    Some(e) => match self.eval_expr(e)? {
                        Value::Int(i) => usize::try_from(i).unwrap_or(0),
                        _ => 0,
                    },
                    None => 0,
                };
                let hi = match end {
                    Some(e) => match self.eval_expr(e)? {
                        Value::Int(i) => usize::try_from(i).unwrap_or(len),
                        _ => len,
                    },
                    None => len,
                };
                Ok(Value::Text(text::slice_chars(&s, lo, hi)))
            }
            _ => Ok(Value::Null),
        }
    }

    fn eval_or(&mut self, left: &Expr, action: &OrAction) -> Result<Value, Control> {
        let v = self.eval_expr(left)?;
        if !matches!(v, Value::Err { .. } | Value::Null) {
            return Ok(v);
        }
        match action {
            OrAction::Default(def) => self.eval_expr(def),
            OrAction::Return(opt) => {
                let ret = match opt {
                    Some(e) => self.eval_expr(e)?,
                    None => v,
                };
                Err(Control::Return(ret))
            }
            OrAction::Exit(opt) => {
                let msg = match opt {
                    Some(e) => Some(show_value(&self.eval_expr(e)?)),
                    None => Some(show_value(&v)),
                };
                Err(Control::Exit(msg))
            }
            OrAction::Skip => Err(Control::Skip),
            OrAction::Stop => Err(Control::Stop),
        }
    }

    fn eval_for(&mut self, kind: &ForKind, body: &Block, line: usize) -> Result<Value, Control> {
        match kind {
            ForKind::Each { pat, iter, .. } => {
                let raw_iter = self.eval_expr(iter)?;
                let seq = match raw_iter {
                    Value::List(xs) => xs,
                    Value::Stream(op) => self.materialize_stream(*op)?,
                    _ => Vec::new(),
                };
                let prev_yield = self.yield_buf.replace(Vec::new());
                for item in seq {
                    self.step(line)?;
                    self.scopes.push(BTreeMap::new());
                    self.bind_pattern(pat, item);
                    let ctrl = self.exec_block(body);
                    self.scopes.pop();
                    match ctrl {
                        Control::Next | Control::Skip => {}
                        Control::Stop => break,
                        other => {
                            self.yield_buf = prev_yield;
                            return Err(other);
                        }
                    }
                }
                let yielded = self.yield_buf.take().unwrap_or_default();
                self.yield_buf = prev_yield;
                if yielded.is_empty() {
                    Ok(Value::Void)
                } else {
                    Ok(Value::List(yielded))
                }
            }
            ForKind::While(cond) => {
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
            ForKind::Forever => {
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
        }
    }

    fn eval_mem_limit(&mut self, args: &[(bool, Expr)], line: usize) -> Result<Value, Control> {
        let limit_val = args
            .first()
            .map(|(_, e)| self.eval_expr(e))
            .transpose()?
            .unwrap_or(Value::Int(65_536));
        let limit_bytes = match limit_val {
            Value::Int(n) => u64::try_from(n).unwrap_or(65_536),
            Value::Text(s) => parse_mem_bytes(&s).unwrap_or(65_536),
            _ => 65_536,
        };
        let Some((_, body_expr)) = args.get(1) else {
            return Ok(Value::Void);
        };
        let closure = self.eval_expr(body_expr)?;
        self.boundaries.push(MemBoundary::new(limit_bytes));
        let res = self.invoke_value(closure, Vec::new(), line);
        self.boundaries.pop();
        match res {
            Ok(v) | Err(Control::Return(v @ Value::Err { .. })) => Ok(v),
            Err(other) => Err(other),
        }
    }

    fn eval_call_values(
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
            if let Some(res) = self.eval_std_call(mod_name, field, &args) {
                return Ok(res);
            }
        }
        if let Expr::Ident { name, .. } = callee {
            if let Some(res) = self.eval_builtin(name, &args, line)? {
                return Ok(res);
            }
            if let Some(overloads) = self.functions.get(name).cloned()
                && let Some(fd) = overloads.first()
            {
                return self.invoke_fn(fd, &args, line);
            }
        }
        let target = self.eval_expr(callee)?;
        self.invoke_value(target, args, line)
    }

    fn invoke_fn(&mut self, fd: &FnDecl, args: &[Value], line: usize) -> Result<Value, Control> {
        self.step(line)?;
        if fd.ret.as_ref().is_some_and(|r| r.is_yield) {
            return Ok(Value::Stream(Box::new(StreamOp::Gen {
                fd: Box::new(fd.clone()),
                args: args.to_vec(),
                line,
            })));
        }
        self.run_fn_body(fd, args)
    }

    pub(crate) fn materialize_stream(&mut self, op: StreamOp) -> Result<Vec<Value>, Control> {
        let mut stages = Vec::new();
        let mut limit = None;
        let mut cur = op;
        loop {
            match cur {
                StreamOp::Gen { fd, args, .. } => {
                    stages.reverse();
                    if limit == Some(0) {
                        return Ok(Vec::new());
                    }
                    let prev = self.stream_consumer.replace(StreamConsumer {
                        stages,
                        limit,
                        out: Vec::new(),
                    });
                    let ctrl = self.run_fn_body(&fd, &args);
                    let consumer = self.stream_consumer.take();
                    self.stream_consumer = prev;
                    return match ctrl {
                        Ok(_) | Err(Control::StopGenerator) => {
                            Ok(consumer.map_or_else(Vec::new, |c| c.out))
                        }
                        Err(other) => Err(other),
                    };
                }
                StreamOp::Filter { inner, pred, line } => {
                    stages.push(StreamStage::Filter { pred, line });
                    cur = *inner;
                }
                StreamOp::Map { inner, func, line } => {
                    stages.push(StreamStage::Map { func, line });
                    cur = *inner;
                }
                StreamOp::Take { inner, limit: lim } => {
                    limit = Some(limit.map_or(lim, |prev: usize| prev.min(lim)));
                    cur = *inner;
                }
            }
        }
    }

    fn exec_yield(&mut self, value: &Expr, line: usize) -> Control {
        if let Err(c) = self.step(line) {
            return c;
        }
        let val = match self.eval_expr(value) {
            Ok(v) => v,
            Err(c) => return c,
        };
        if self.stream_consumer.is_some() {
            return self.feed_stream_consumer(val);
        }
        if let Some(buf) = &mut self.yield_buf {
            buf.push(val);
        }
        Control::Next
    }

    fn feed_stream_consumer(&mut self, mut val: Value) -> Control {
        let Some(mut consumer) = self.stream_consumer.take() else {
            return Control::Next;
        };
        let mut keep = true;
        for stage in &consumer.stages {
            match stage {
                StreamStage::Filter { pred, line } => {
                    match self.invoke_value(pred.clone(), vec![val.clone()], *line) {
                        Ok(Value::Bool(true)) => {}
                        Ok(_) => {
                            keep = false;
                            break;
                        }
                        Err(c) => {
                            self.stream_consumer = Some(consumer);
                            return c;
                        }
                    }
                }
                StreamStage::Map { func, line } => {
                    match self.invoke_value(func.clone(), vec![val], *line) {
                        Ok(mapped) => val = mapped,
                        Err(c) => {
                            self.stream_consumer = Some(consumer);
                            return c;
                        }
                    }
                }
            }
        }
        let mut done = false;
        if keep {
            consumer.out.push(val);
            if let Some(lim) = consumer.limit
                && consumer.out.len() >= lim
            {
                done = true;
            }
        }
        self.stream_consumer = Some(consumer);
        if done {
            Control::StopGenerator
        } else {
            Control::Next
        }
    }

    fn run_fn_body(&mut self, fd: &FnDecl, args: &[Value]) -> Result<Value, Control> {
        self.scopes.push(BTreeMap::new());
        for (idx, param) in fd.params.iter().enumerate() {
            let val = if let Some(v) = args.get(idx) {
                v.clone()
            } else if let Some(def) = &param.default {
                self.eval_expr(def)?
            } else {
                Value::Null
            };
            self.bind_pattern(&param.pat, val);
        }
        let ctrl = self.exec_block(&fd.body);
        self.scopes.pop();
        match ctrl {
            Control::Next => Ok(Value::Void),
            Control::Return(v) => Ok(v),
            other => Err(other),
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

    fn bind_pattern(&mut self, pat: &Pattern, val: Value) {
        match pat {
            Pattern::Ident(n) if n != "_" => {
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(n.clone(), val);
                }
            }
            Pattern::List(items) => {
                let elems = match val {
                    Value::List(xs) => xs,
                    _ => Vec::new(),
                };
                for (i, item) in items.iter().enumerate() {
                    match item {
                        ListPatItem::Item { pat, .. } => {
                            let v = elems.get(i).cloned().unwrap_or(Value::Null);
                            self.bind_pattern(pat, v);
                        }
                        ListPatItem::Rest(name) => {
                            let rest = elems.get(i..).map_or_else(Vec::new, ToOwned::to_owned);
                            if let Some(scope) = self.scopes.last_mut() {
                                scope.insert(name.clone(), Value::List(rest));
                            }
                        }
                    }
                }
            }
            Pattern::Record(fields) => {
                let mut map = match val {
                    Value::Record(m) => m,
                    _ => BTreeMap::new(),
                };
                for f in fields {
                    match f {
                        RecPatField::Field { name, pat, .. } => {
                            let v = map.remove(name).unwrap_or(Value::Null);
                            self.bind_pattern(pat, v);
                        }
                        RecPatField::Rest(name) => {
                            if let Some(scope) = self.scopes.last_mut() {
                                scope.insert(name.clone(), Value::Record(std::mem::take(&mut map)));
                            }
                        }
                    }
                }
            }
            Pattern::Ident(_) => {}
        }
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        self.scopes.iter().rev().find_map(|s| s.get(name).cloned())
    }

    fn assign_var(&mut self, name: &str, val: Value) {
        for scope in self.scopes.iter_mut().rev() {
            if scope.contains_key(name) {
                scope.insert(name.to_owned(), val);
                return;
            }
        }
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), val);
        }
    }
}

fn match_is_target(val: &Value, target: &IsTarget, bindings: &mut Vec<(Pattern, Value)>) -> bool {
    match target {
        IsTarget::Null => matches!(val, Value::Null),
        IsTarget::Named {
            path,
            bindings: pats,
        } => {
            if path.len() == 2 {
                if let Value::Enum {
                    enum_name,
                    variant,
                    fields,
                } = val
                    && *enum_name == path[0]
                    && *variant == path[1]
                {
                    for (p, f) in pats.iter().zip(fields.iter()) {
                        bindings.push((p.clone(), f.clone()));
                    }
                    return true;
                }
                return false;
            }
            match path.first().map(String::as_str) {
                Some("int") => matches!(val, Value::Int(_)),
                Some("float") => matches!(val, Value::Float(_)),
                Some("text") => matches!(val, Value::Text(_)),
                Some("bool") => matches!(val, Value::Bool(_)),
                Some(kind) => matches!(val, Value::Err { kind: k, .. } if k == kind),
                None => false,
            }
        }
    }
}

fn make_float_value(value: f64, unit: Option<&str>) -> Value {
    if let Some(u) = unit {
        let dims = parse_unit_dims(u);
        Value::Quantity(value, dims)
    } else {
        Value::Float(value)
    }
}

fn parse_unit_dims(unit: &str) -> BTreeMap<String, i32> {
    let mut dims = BTreeMap::new();
    let (num, den) = match unit.split_once('/') {
        Some((n, d)) => (n, Some(d)),
        None => (unit, None),
    };
    add_unit_factors(&mut dims, num, 1);
    if let Some(d) = den {
        add_unit_factors(&mut dims, d, -1);
    }
    dims.retain(|_, v| *v != 0);
    dims
}

fn add_unit_factors(dims: &mut BTreeMap<String, i32>, part: &str, sign: i32) {
    for tok in part.split('*').map(str::trim) {
        if tok.is_empty() || tok == "1" {
            continue;
        }
        let (base, pow) = match tok.split_once('^') {
            Some((b, p)) => (b.trim(), p.trim().parse::<i32>().unwrap_or(1)),
            None => (tok, 1),
        };
        *dims.entry(base.to_owned()).or_insert(0) += sign * pow;
    }
}

fn combine_dims(
    a: &BTreeMap<String, i32>,
    b: &BTreeMap<String, i32>,
    sign: i32,
) -> BTreeMap<String, i32> {
    let mut out = a.clone();
    for (k, v) in b {
        *out.entry(k.clone()).or_insert(0) += sign * v;
    }
    out.retain(|_, v| *v != 0);
    out
}

fn apply_binary(op: BinOp, lv: &Value, rv: &Value, line: usize) -> Result<Value, Control> {
    if let Some(q) = apply_quantity_binary(op, lv, rv) {
        return Ok(q);
    }
    match (op, lv, rv) {
        (BinOp::Eq, _, _) => Ok(Value::Bool(lv == rv)),
        (BinOp::Ne, _, _) => Ok(Value::Bool(lv != rv)),
        (BinOp::Add, Value::Int(a), Value::Int(b)) => a
            .checked_add(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Sub, Value::Int(a), Value::Int(b)) => a
            .checked_sub(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Mul, Value::Int(a), Value::Int(b)) => a
            .checked_mul(*b)
            .map(Value::Int)
            .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
        (BinOp::Rem, Value::Int(a), Value::Int(b)) => {
            if *b == 0 {
                return Err(Control::Fault(VmFault::new(
                    "F004",
                    line,
                    "division by zero",
                )));
            }
            a.checked_rem(*b)
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))
        }
        (BinOp::Pow, Value::Int(a), Value::Int(b)) => {
            let exp = u32::try_from(*b)
                .map_err(|_| Control::Fault(VmFault::new("F002", line, "negative exponent")))?;
            a.checked_pow(exp)
                .map(Value::Int)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))
        }
        (BinOp::Lt, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a >= b)),
        (BinOp::Add, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
        (BinOp::Sub, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a - b)),
        (BinOp::Mul, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a * b)),
        (BinOp::Div, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a / b)),
        (BinOp::Pow, Value::Float(a), Value::Float(b)) => Ok(Value::Float(a.powf(*b))),
        #[allow(clippy::cast_precision_loss)]
        (BinOp::Pow, Value::Float(a), Value::Int(b)) => Ok(Value::Float(a.powf(*b as f64))),
        (BinOp::Lt, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a < b)),
        (BinOp::Le, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a <= b)),
        (BinOp::Gt, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a > b)),
        (BinOp::Ge, Value::Float(a), Value::Float(b)) => Ok(Value::Bool(a >= b)),
        (BinOp::Add, Value::Text(a), Value::Text(b)) => Ok(Value::Text(format!("{a}{b}"))),
        (BinOp::Add, Value::List(a), Value::List(b)) => {
            let mut out = a.clone();
            out.extend(b.clone());
            Ok(Value::List(out))
        }
        _ => Ok(Value::Null),
    }
}

fn apply_quantity_binary(op: BinOp, lv: &Value, rv: &Value) -> Option<Value> {
    match (op, lv, rv) {
        (BinOp::Add, Value::Quantity(a, da), Value::Quantity(b, _)) => {
            Some(Value::Quantity(a + b, da.clone()))
        }
        (BinOp::Sub, Value::Quantity(a, da), Value::Quantity(b, _)) => {
            Some(Value::Quantity(a - b, da.clone()))
        }
        (BinOp::Mul, Value::Quantity(a, da), Value::Quantity(b, db)) => {
            Some(Value::Quantity(a * b, combine_dims(da, db, 1)))
        }
        (BinOp::Div, Value::Quantity(a, da), Value::Quantity(b, db)) => {
            Some(Value::Quantity(a / b, combine_dims(da, db, -1)))
        }
        (BinOp::Mul, Value::Quantity(a, da), Value::Float(b))
        | (BinOp::Mul, Value::Float(b), Value::Quantity(a, da)) => {
            Some(Value::Quantity(a * b, da.clone()))
        }
        _ => None,
    }
}

pub(crate) fn validation_err(field: &str, msg: &str) -> Value {
    let mut fields = BTreeMap::new();
    fields.insert("field".to_owned(), Value::Text(field.to_owned()));
    Value::Err {
        kind: "ValidationError".to_owned(),
        message: if field.is_empty() {
            msg.to_owned()
        } else {
            format!("{field}: {msg}")
        },
        fields,
    }
}

pub(crate) fn json_to_value(v: serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::Text(s),
        serde_json::Value::Array(arr) => Value::List(arr.into_iter().map(json_to_value).collect()),
        serde_json::Value::Object(obj) => Value::Record(
            obj.into_iter()
                .map(|(k, val)| (k, json_to_value(val)))
                .collect(),
        ),
    }
}

fn parse_mem_bytes(raw: &str) -> Option<u64> {
    let s = raw.trim();
    let (n, mult) = if let Some(x) = s.strip_suffix("MB") {
        (x, 1024 * 1024)
    } else if let Some(x) = s.strip_suffix("KB") {
        (x, 1024)
    } else if let Some(x) = s.strip_suffix('B') {
        (x, 1)
    } else {
        (s, 1)
    };
    n.trim().parse::<u64>().ok()?.checked_mul(mult)
}

pub(crate) fn as_i64(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Int(n)) => *n,
        _ => 0,
    }
}

#[allow(clippy::cast_sign_loss)]
pub(crate) fn as_u64(v: Option<&Value>) -> u64 {
    as_i64(v) as u64
}

pub(crate) fn as_f64(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Float(f)) => *f,
        #[allow(clippy::cast_precision_loss)]
        Some(Value::Int(i)) => *i as f64,
        _ => 0.0,
    }
}

pub(crate) fn extract_floats(v: Option<&Value>) -> Vec<f64> {
    match v {
        Some(Value::List(xs)) => xs
            .iter()
            .filter_map(|x| match x {
                Value::Float(f) => Some(*f),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}
