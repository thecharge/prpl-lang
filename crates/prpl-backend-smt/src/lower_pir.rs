//! Symbolic PIR-to-SMT-LIB2 statement & function lowering (`Task 7.2`).

use crate::lower_expr::{eval_expr, merge_sym_val, smt_and, smt_implies, smt_not, sym_val_as_bool};
use crate::smtlib::{SmtObligation, SmtSort, SmtVarInfo, bv64_lit, fp64_lit};
use prpl_pir::lower::input::PirInput;
use prpl_pir::{
    PirBound, PirExpr, PirFn, PirListPatItem, PirModule, PirPattern, PirProve, PirRecPatField,
    PirStmt,
};
use prpl_syntax::ast::{AssignOp, BinOp};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Symbolic value tracked during SSA scalarization into SMT-LIB2.
#[derive(Debug, Clone)]
pub(crate) enum SymVal {
    /// 64-bit bit-vector term (with constant folding hint when known).
    Bv64 {
        term: String,
        signed: bool,
        const_val: Option<i64>,
    },
    /// IEEE 754 `Float64` term.
    Float64(String),
    /// Boolean term.
    Bool(String),
    /// Concrete text carried through record construction and field selection.
    Text(String),
    /// Fixed-length scalarized array.
    Array(Vec<SymVal>),
    /// Scalarized record value.
    Record(BTreeMap<String, SymVal>),
}

/// Early-return tracking inside a symbolically executed function body.
#[derive(Debug, Clone, Default)]
pub(crate) struct ReturnState {
    /// Boolean SMT term that is `true` on paths that have already returned.
    pub returned: Option<String>,
    /// Merged return value across returned paths.
    pub value: Option<SymVal>,
}

struct ExecFrame<'a> {
    env: &'a mut BTreeMap<String, SymVal>,
    pc: &'a str,
    ret: &'a mut ReturnState,
}

/// Mutable lowering context for one `PirProve` obligation.
pub(crate) struct SmtCtx<'a> {
    pub fns: BTreeMap<String, &'a PirFn>,
    pub unroll_bound: usize,
    pub decls: String,
    pub defs: String,
    pub assumptions: Vec<String>,
    pub completed: Option<String>,
    pub assertion_paths: Vec<String>,
    pub unsupported_line: Option<usize>,
    pub unsupported_input: Option<usize>,
    pub assertions: Vec<String>,
    pub zero_checks: Vec<String>,
    pub overflow_checks: Vec<String>,
    pub vars: Vec<SmtVarInfo>,
    pub uses_float: bool,
    pub unsupported: Option<&'static str>,
    pub obligation_count: usize,
    pub next_tmp: usize,
    pub call_depth: usize,
}

impl<'a> SmtCtx<'a> {
    fn new(pir: &'a PirModule, unroll_bound: usize) -> Self {
        let mut fns = BTreeMap::new();
        for f in &pir.functions {
            fns.insert(f.name.clone(), f);
        }
        Self {
            fns,
            unroll_bound,
            decls: String::new(),
            defs: String::new(),
            assumptions: Vec::new(),
            completed: None,
            assertion_paths: Vec::new(),
            unsupported_line: None,
            unsupported_input: None,
            assertions: Vec::new(),
            zero_checks: Vec::new(),
            overflow_checks: Vec::new(),
            vars: Vec::new(),
            uses_float: false,
            unsupported: None,
            obligation_count: 0,
            next_tmp: 0,
            call_depth: 0,
        }
    }

    /// Bind an SSA temporary `(define-fun __tN () <sort> <expr>)` to avoid term blowup.
    pub(crate) fn def_tmp(&mut self, sort: SmtSort, expr: &str) -> String {
        let name = format!("__t{}", self.next_tmp);
        self.next_tmp += 1;
        let _ = writeln!(
            self.defs,
            "(define-fun {name} () {} {expr})",
            sort.smt2_name()
        );
        name
    }

    pub(crate) fn push_overflow(&mut self, pc: &str, ovf_expr: &str) {
        let guarded = smt_and(&self.live(pc), ovf_expr);
        let name = self.def_tmp(SmtSort::Bool, &guarded);
        self.overflow_checks.push(name);
    }

    pub(crate) fn bound_condition(
        &mut self,
        name: &str,
        sort: SmtSort,
        bound: PirBound,
        lower: bool,
    ) -> Option<String> {
        let fp_op = if lower { "fp.geq" } else { "fp.leq" };
        let term = match (sort, bound) {
            (SmtSort::Bv64 { .. }, PirBound::Int(n)) => {
                let op = if lower { "bvsge" } else { "bvsle" };
                format!("({op} {name} {})", bv64_lit(n))
            }
            (SmtSort::Float64, PirBound::Float(n)) => format!("({fp_op} {name} {})", fp64_lit(n)),
            (SmtSort::Float64, PirBound::Int(n)) => {
                // Round the endpoint toward the admissible floating-point values.
                let round = if lower { "RTP" } else { "RTN" };
                format!("({fp_op} {name} ((_ to_fp 11 53) {round} {}))", bv64_lit(n))
            }
            (SmtSort::Bv64 { .. }, PirBound::Float(n)) => {
                self.uses_float = true;
                let round = if lower { "RTN" } else { "RTP" };
                format!("({fp_op} ((_ to_fp 11 53) {round} {name}) {})", fp64_lit(n))
            }
            (SmtSort::Bool, _) => return None,
        };
        Some(term)
    }

    pub(crate) fn exec_stmts(
        &mut self,
        stmts: &[PirStmt],
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
        ret: &mut ReturnState,
    ) {
        for stmt in stmts {
            let active_pc = match &ret.returned {
                Some(rf) => smt_and(pc, &smt_not(rf)),
                None => pc.to_owned(),
            };
            self.exec_stmt(stmt, env, &active_pc, ret);
        }
    }

    fn exec_stmt(
        &mut self,
        stmt: &PirStmt,
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
        ret: &mut ReturnState,
    ) {
        match stmt {
            PirStmt::Let {
                name, input, value, ..
            } => self.exec_let(name, input.as_deref(), value, env, pc),
            PirStmt::LetPattern { pattern, value, .. } => {
                let val = eval_expr(self, value, env, pc);
                bind_pattern(pattern, &val, env);
            }
            PirStmt::Assign {
                name, op, value, ..
            } => self.exec_assign(name, *op, value, env, pc),
            PirStmt::AssignTarget {
                contract: Some(_), ..
            } => {
                self.unsupported = Some(prpl_diag::error_text!(solver_record_store));
            }
            PirStmt::AssignTarget {
                target,
                op,
                value,
                guard,
                ..
            } => {
                if *op != AssignOp::Set
                    || self
                        .exec_assign_target(target, value, guard.as_ref(), env, pc)
                        .is_none()
                {
                    self.unsupported
                        .get_or_insert(prpl_diag::error_text!(solver_record_store));
                }
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => self.exec_if(cond, then_body, else_body, env, pc, ret),
            PirStmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => self.exec_for_range(
                var,
                (start, end, *inclusive),
                body,
                &mut ExecFrame { env, pc, ret },
            ),
            PirStmt::While { cond, body } => self.exec_while(cond, body, env, pc, ret),
            PirStmt::Forever { body } => self.exec_while(&PirExpr::Bool(true), body, env, pc, ret),
            PirStmt::Return(opt) => self.exec_return(opt.as_ref(), env, pc, ret),
            PirStmt::Assert { cond, line, .. } => {
                self.exec_assert(cond, env, pc);
                self.locate_unsupported(*line);
            }
            PirStmt::Expr(expr) => self.exec_expr_stmt(expr, env, pc),
            other => self.exec_other_stmt(other),
        }
    }

    fn exec_other_stmt(&mut self, stmt: &PirStmt) {
        if !matches!(stmt, PirStmt::Skip | PirStmt::Stop) {
            self.unsupported
                .get_or_insert(prpl_diag::error_text!(solver_statement));
        }
    }

    fn exec_let(
        &mut self,
        name: &str,
        input: Option<&PirInput>,
        value: &PirExpr,
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
    ) {
        let val = if let Some(input) = input {
            let Some(domain) = &input.domain else {
                // Prefer the first expression using an unmodelled value. If it
                // stays unused its declaration still needs a nonempty domain.
                self.unsupported_input.get_or_insert(input.line);
                env.remove(name);
                return;
            };
            self.declare_input(name, domain)
        } else {
            eval_expr(self, value, env, pc)
        };
        env.insert(name.to_owned(), val);
    }

    fn exec_expr_stmt(&mut self, expr: &PirExpr, env: &mut BTreeMap<String, SymVal>, pc: &str) {
        if let PirExpr::Call { callee, args, .. } = expr
            && let Some(arg) = args.first()
        {
            if callee == "assume" {
                let c = sym_val_as_bool(&eval_expr(self, arg, env, pc));
                self.assumptions.push(smt_implies(&self.live(pc), &c));
                return;
            }
            if callee == "assert" {
                self.exec_assert(arg, env, pc);
                return;
            }
        }
        let _ = eval_expr(self, expr, env, pc);
    }

    fn exec_assign(
        &mut self,
        name: &str,
        op: AssignOp,
        value: &PirExpr,
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
    ) {
        let rhs = eval_expr(self, value, env, pc);
        let next = if op == AssignOp::Set {
            rhs
        } else {
            let bin = match op {
                AssignOp::Add => BinOp::Add,
                AssignOp::Sub => BinOp::Sub,
                AssignOp::Mul => BinOp::Mul,
                AssignOp::Div => BinOp::Div,
                AssignOp::Set => unreachable!(),
            };
            let lhs = env.get(name).cloned().unwrap_or_else(|| SymVal::Bv64 {
                term: bv64_lit(0),
                signed: true,
                const_val: Some(0),
            });
            crate::lower_expr::eval_binary_vals(self, bin, &lhs, &rhs, pc)
        };
        env.insert(name.to_owned(), next);
    }

    fn exec_assign_target(
        &mut self,
        target: &PirExpr,
        value: &PirExpr,
        guard: Option<&prpl_syntax::range_guard::Guard>,
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
    ) -> Option<()> {
        let PirExpr::Index { base, index, .. } = target else {
            return None;
        };
        let PirExpr::Var(name, _) = base.as_ref() else {
            return None;
        };
        let rhs = eval_expr(self, value, env, pc);
        let idx = eval_expr(self, index, env, pc);
        let SymVal::Array(elems) = env.get(name)?.clone() else {
            return None;
        };
        let offset = crate::lower_expr::checked_offset(self, idx, elems.len(), pc)?;
        let mut updated = SymVal::Array(update_array_elem(self, elems, &offset, &rhs));
        if let Some(plan) = guard {
            updated = crate::lower_expr::guards::evaluate(self, plan, updated, pc);
        }
        env.insert(name.clone(), updated);
        Some(())
    }

    fn exec_if(
        &mut self,
        cond: &PirExpr,
        then_body: &[PirStmt],
        else_body: &[PirStmt],
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
        ret: &mut ReturnState,
    ) {
        let raw = sym_val_as_bool(&eval_expr(self, cond, env, pc));
        let c = self.def_tmp(SmtSort::Bool, &raw);
        let then_pc = smt_and(pc, &c);
        let else_pc = smt_and(pc, &smt_not(&c));

        let mut then_env = env.clone();
        let mut then_ret = ret.clone();
        self.exec_stmts(then_body, &mut then_env, &then_pc, &mut then_ret);

        let mut else_env = env.clone();
        let mut else_ret = ret.clone();
        self.exec_stmts(else_body, &mut else_env, &else_pc, &mut else_ret);

        let keys: Vec<String> = env.keys().cloned().collect();
        for k in keys {
            if let (Some(tv), Some(ev)) = (then_env.get(&k), else_env.get(&k)) {
                let merged = merge_sym_val(self, &c, tv, ev);
                env.insert(k, merged);
            }
        }
        *ret = merge_return_state(self, &c, &then_ret, &else_ret);
    }

    fn exec_for_range(
        &mut self,
        var: &str,
        (start, end, inclusive): (&PirExpr, &PirExpr, bool),
        body: &[PirStmt],
        frame: &mut ExecFrame<'_>,
    ) {
        let s_val = eval_expr(self, start, frame.env, frame.pc);
        let e_val = eval_expr(self, end, frame.env, frame.pc);
        if let (
            SymVal::Bv64 {
                const_val: Some(s), ..
            },
            SymVal::Bv64 {
                const_val: Some(e), ..
            },
        ) = (&s_val, &e_val)
        {
            let count =
                usize::try_from((i128::from(*e) - i128::from(*s) + i128::from(inclusive)).max(0))
                    .unwrap_or(usize::MAX);
            for step in 0..count.min(self.unroll_bound) {
                let cur = s + i64::try_from(step).unwrap_or(0);
                frame.env.insert(
                    var.to_owned(),
                    SymVal::Bv64 {
                        term: bv64_lit(cur),
                        signed: true,
                        const_val: Some(cur),
                    },
                );
                self.exec_stmts(body, frame.env, frame.pc, frame.ret);
            }
            if count > self.unroll_bound {
                self.finish_loop(frame.pc, frame.ret, "true");
            }
            return;
        }
        self.exec_symbolic_for_range(var, (&s_val, &e_val, inclusive), body, frame);
    }

    fn exec_symbolic_for_range(
        &mut self,
        var: &str,
        (s_val, e_val, inclusive): (&SymVal, &SymVal, bool),
        body: &[PirStmt],
        frame: &mut ExecFrame<'_>,
    ) {
        let (SymVal::Bv64 { term: s_term, .. }, SymVal::Bv64 { term: e_term, .. }) = (s_val, e_val)
        else {
            self.unsupported
                .get_or_insert(prpl_diag::error_text!(solver_expression));
            return;
        };
        // For an increasing signed range the unsigned difference is its exact
        // length, even when it exceeds i64::MAX. Do not wrap a past-end cursor.
        let length = format!("(bvsub {e_term} {s_term})");
        let (order, within) = if inclusive {
            ("bvsle", "bvuge")
        } else {
            ("bvslt", "bvugt")
        };
        let increasing = format!("({order} {s_term} {e_term})");
        for step in 0..=self.unroll_bound {
            let offset = bv64_lit(i64::try_from(step).unwrap_or(0));
            let in_bounds = self.def_tmp(
                SmtSort::Bool,
                &format!("(and {increasing} ({within} {length} {offset}))"),
            );
            if step == self.unroll_bound {
                self.finish_loop(frame.pc, frame.ret, &in_bounds);
                break;
            }
            let cur_term = self.def_tmp(
                SmtSort::Bv64 { signed: true },
                &format!("(bvadd {s_term} {offset})"),
            );
            let step_pc = smt_and(frame.pc, &in_bounds);

            let mut step_env = frame.env.clone();
            step_env.insert(
                var.to_owned(),
                SymVal::Bv64 {
                    term: cur_term,
                    signed: true,
                    const_val: None,
                },
            );
            let mut step_ret = frame.ret.clone();
            self.exec_stmts(body, &mut step_env, &step_pc, &mut step_ret);

            let keys: Vec<String> = frame.env.keys().cloned().collect();
            for k in keys {
                if let (Some(nv), Some(ov)) = (step_env.get(&k), frame.env.get(&k)) {
                    let merged = merge_sym_val(self, &in_bounds, nv, ov);
                    frame.env.insert(k, merged);
                }
            }
            *frame.ret = merge_return_state(self, &in_bounds, &step_ret, frame.ret);
        }
    }

    fn exec_while(
        &mut self,
        cond: &PirExpr,
        body: &[PirStmt],
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
        ret: &mut ReturnState,
    ) {
        let mut running = pc.to_owned();
        for step in 0..=self.unroll_bound {
            let active = self.active(&running, ret);
            let raw = sym_val_as_bool(&eval_expr(self, cond, env, &active));
            if step == self.unroll_bound {
                self.finish_loop(&running, ret, &raw);
                break;
            }
            let c = self.def_tmp(SmtSort::Bool, &smt_and(&active, &raw));
            running.clone_from(&c);
            let step_pc = smt_and(pc, &c);
            let mut step_env = env.clone();
            let mut step_ret = ret.clone();
            self.exec_stmts(body, &mut step_env, &step_pc, &mut step_ret);

            let keys: Vec<String> = env.keys().cloned().collect();
            for k in keys {
                if let (Some(nv), Some(ov)) = (step_env.get(&k), env.get(&k)) {
                    let merged = merge_sym_val(self, &c, nv, ov);
                    env.insert(k, merged);
                }
            }
            *ret = merge_return_state(self, &c, &step_ret, ret);
        }
    }

    fn exec_return(
        &mut self,
        opt: Option<&PirExpr>,
        env: &BTreeMap<String, SymVal>,
        pc: &str,
        ret: &mut ReturnState,
    ) {
        let val = opt.map_or_else(
            || SymVal::Bv64 {
                term: bv64_lit(0),
                signed: true,
                const_val: Some(0),
            },
            |e| eval_expr(self, e, env, pc),
        );
        ret.value = Some(match (&ret.returned, &ret.value) {
            (Some(prev_rf), Some(prev_val)) => merge_sym_val(self, prev_rf, prev_val, &val),
            _ => val,
        });
        ret.returned = Some("true".to_owned());
    }
}

/// Lower one `PirProve` declaration into executable SMT-LIB2 scripts.
pub(crate) fn lower_one_pir_prove(pir: &PirModule, prove: &PirProve) -> SmtObligation {
    let bound = prove.bound.unwrap_or(8).clamp(1, 256);
    let mut ctx = SmtCtx::new(pir, bound);
    let mut env = BTreeMap::new();
    let mut ret = ReturnState::default();
    ctx.exec_stmts(&prove.body, &mut env, "true", &mut ret);

    if ctx.unsupported.is_none()
        && let Some(line) = ctx.unsupported_input
    {
        ctx.unsupported = Some(prpl_diag::error_text!(solver_expression));
        ctx.locate_unsupported(line);
    }
    crate::obligation::finish(ctx, prove)
}

fn bind_pattern(pat: &PirPattern, val: &SymVal, env: &mut BTreeMap<String, SymVal>) {
    match pat {
        PirPattern::Ident(name) if name != "_" => {
            env.insert(name.clone(), val.clone());
        }
        PirPattern::Record(fields) => {
            if let SymVal::Record(map) = val {
                for f in fields {
                    if let PirRecPatField::Field { name, pat, .. } = f
                        && let Some(fv) = map.get(name)
                    {
                        bind_pattern(pat, fv, env);
                    }
                }
            }
        }
        PirPattern::List(items) => {
            if let SymVal::Array(elems) = val {
                for (i, item) in items.iter().enumerate() {
                    if let PirListPatItem::Item { pat, .. } = item
                        && let Some(ev) = elems.get(i)
                    {
                        bind_pattern(pat, ev, env);
                    }
                }
            }
        }
        PirPattern::Ident(_) => {}
    }
}

fn update_array_elem(
    ctx: &mut SmtCtx<'_>,
    mut elems: Vec<SymVal>,
    offset: &str,
    rhs: &SymVal,
) -> Vec<SymVal> {
    for (i, elem) in elems.iter_mut().enumerate() {
        let eq = format!(
            "(= {offset} {})",
            bv64_lit(i64::try_from(i).expect("array length fits i64"))
        );
        *elem = merge_sym_val(ctx, &eq, rhs, elem);
    }
    elems
}

fn merge_return_state(
    ctx: &mut SmtCtx<'_>,
    cond: &str,
    then_ret: &ReturnState,
    else_ret: &ReturnState,
) -> ReturnState {
    let returned = match (&then_ret.returned, &else_ret.returned) {
        (None, None) => None,
        (Some(t), None) => Some(ctx.def_tmp(SmtSort::Bool, &smt_and(cond, t))),
        (None, Some(e)) => Some(ctx.def_tmp(SmtSort::Bool, &smt_and(&smt_not(cond), e))),
        (Some(t), Some(e)) => Some(ctx.def_tmp(SmtSort::Bool, &format!("(ite {cond} {t} {e})"))),
    };
    let value = match (&then_ret.value, &else_ret.value) {
        (Some(tv), Some(ev)) => Some(merge_sym_val(ctx, cond, tv, ev)),
        (Some(tv), None) => Some(tv.clone()),
        (None, Some(ev)) => Some(ev.clone()),
        (None, None) => None,
    };
    ReturnState { returned, value }
}
