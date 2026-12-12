//! Symbolic PIR-to-SMT-LIB2 statement & function lowering (`Task 7.2`).

use crate::lower_expr::{eval_expr, merge_sym_val, smt_and, smt_implies, smt_not, sym_val_as_bool};
use crate::smtlib::{SmtObligation, SmtSort, SmtVarInfo, bv64_lit, fp64_lit};
use prpl_check::Ty;
use prpl_pir::{
    PirExpr, PirFn, PirListPatItem, PirModule, PirPattern, PirProve, PirRecPatField, PirStmt,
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
    pub pir: &'a PirModule,
    pub fns: BTreeMap<String, &'a PirFn>,
    pub unroll_bound: usize,
    pub decls: String,
    pub defs: String,
    pub assumptions: Vec<String>,
    pub assertions: Vec<String>,
    pub overflow_checks: Vec<String>,
    pub vars: Vec<SmtVarInfo>,
    pub uses_float: bool,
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
            pir,
            fns,
            unroll_bound,
            decls: String::new(),
            defs: String::new(),
            assumptions: Vec::new(),
            assertions: Vec::new(),
            overflow_checks: Vec::new(),
            vars: Vec::new(),
            uses_float: false,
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
        let guarded = smt_and(pc, ovf_expr);
        let name = self.def_tmp(SmtSort::Bool, &guarded);
        self.overflow_checks.push(name);
    }

    fn declare_scalar(&mut self, smt_name: &str, display_name: &str, sort: SmtSort) -> SymVal {
        if sort == SmtSort::Float64 {
            self.uses_float = true;
        }
        let _ = writeln!(
            self.decls,
            "(declare-const {smt_name} {})",
            sort.smt2_name()
        );
        self.vars.push(SmtVarInfo {
            smt_name: smt_name.to_owned(),
            display_name: display_name.to_owned(),
            sort,
        });
        match sort {
            SmtSort::Bv64 { signed } => SymVal::Bv64 {
                term: smt_name.to_owned(),
                signed,
                const_val: None,
            },
            SmtSort::Float64 => SymVal::Float64(smt_name.to_owned()),
            SmtSort::Bool => SymVal::Bool(smt_name.to_owned()),
        }
    }

    fn declare_any(&mut self, name: &str, ty: &Ty, lo: Option<f64>, hi: Option<f64>) -> SymVal {
        match ty {
            Ty::Float => {
                let v = self.declare_scalar(name, name, SmtSort::Float64);
                if let Some(min) = lo {
                    self.assumptions
                        .push(format!("(fp.geq {name} {})", fp64_lit(min)));
                }
                if let Some(max) = hi {
                    self.assumptions
                        .push(format!("(fp.leq {name} {})", fp64_lit(max)));
                }
                v
            }
            Ty::Bool => self.declare_scalar(name, name, SmtSort::Bool),
            Ty::Record(rec_name) => self.declare_any_record(name, rec_name),
            _ => {
                let v = self.declare_scalar(name, name, SmtSort::Bv64 { signed: true });
                if let Some(min) = lo {
                    #[allow(clippy::cast_possible_truncation)]
                    self.assumptions
                        .push(format!("(bvsge {name} {})", bv64_lit(min as i64)));
                }
                if let Some(max) = hi {
                    #[allow(clippy::cast_possible_truncation)]
                    self.assumptions
                        .push(format!("(bvsle {name} {})", bv64_lit(max as i64)));
                }
                v
            }
        }
    }

    fn declare_any_record(&mut self, base: &str, rec_name: &str) -> SymVal {
        let mut fields = BTreeMap::new();
        let Some(schema) = self.pir.records.get(rec_name) else {
            return SymVal::Record(fields);
        };
        for f in &schema.fields {
            if let Some((elem_name, len)) = self
                .pir
                .record_field_arrays
                .get(&(rec_name.to_owned(), f.name.clone()))
            {
                let sort = elem_name_to_sort(elem_name);
                let mut elems = Vec::with_capacity(*len);
                for idx in 0..*len {
                    let smt = format!("{base}__{}__{idx}", f.name);
                    let disp = format!("{base}.{}[{idx}]", f.name);
                    elems.push(self.declare_scalar(&smt, &disp, sort));
                }
                fields.insert(f.name.clone(), SymVal::Array(elems));
            } else {
                let smt = format!("{base}__{}", f.name);
                let disp = format!("{base}.{}", f.name);
                let cty = self
                    .pir
                    .record_field_c_types
                    .get(&(rec_name.to_owned(), f.name.clone()));
                let sort = field_to_sort(&f.ty, cty.map(String::as_str));
                let val = self.declare_scalar(&smt, &disp, sort);
                fields.insert(f.name.clone(), val);
            }
        }
        SymVal::Record(fields)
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
            PirStmt::Let { name, ty, value } => self.exec_let(name, ty, value, env, pc),
            PirStmt::LetPattern { pattern, value, .. } => {
                let val = eval_expr(self, value, env, pc);
                bind_pattern(pattern, &val, env);
            }
            PirStmt::Assign { name, op, value } => self.exec_assign(name, *op, value, env, pc),
            PirStmt::AssignTarget { target, op, value } => {
                self.exec_assign_target(target, *op, value, env, pc);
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
                body,
            } => self.exec_for_range(var, (start, end), body, &mut ExecFrame { env, pc, ret }),
            PirStmt::While { cond, body } => self.exec_while(cond, body, env, pc, ret),
            PirStmt::Return(opt) => self.exec_return(opt.as_ref(), env, pc, ret),
            PirStmt::Assert { cond, .. } => {
                let c = sym_val_as_bool(&eval_expr(self, cond, env, pc));
                self.obligation_count += 1;
                self.assertions.push(smt_implies(pc, &c));
            }
            PirStmt::Expr(expr) => self.exec_expr_stmt(expr, env, pc),
            _ => {}
        }
    }

    fn exec_let(
        &mut self,
        name: &str,
        ty: &Ty,
        value: &PirExpr,
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
    ) {
        if let Some((lo, hi)) = extract_any_call(value) {
            let sym = self.declare_any(name, ty, lo, hi);
            env.insert(name.to_owned(), sym);
            return;
        }
        let val = eval_expr(self, value, env, pc);
        env.insert(name.to_owned(), val);
    }

    fn exec_expr_stmt(&mut self, expr: &PirExpr, env: &mut BTreeMap<String, SymVal>, pc: &str) {
        if let PirExpr::Call { callee, args, .. } = expr
            && let Some(arg) = args.first()
        {
            if callee == "assume" {
                let c = sym_val_as_bool(&eval_expr(self, arg, env, pc));
                self.assumptions.push(smt_implies(pc, &c));
                return;
            }
            if callee == "assert" {
                let c = sym_val_as_bool(&eval_expr(self, arg, env, pc));
                self.obligation_count += 1;
                self.assertions.push(smt_implies(pc, &c));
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
        op: AssignOp,
        value: &PirExpr,
        env: &mut BTreeMap<String, SymVal>,
        pc: &str,
    ) {
        if op != AssignOp::Set {
            return;
        }
        let rhs = eval_expr(self, value, env, pc);
        if let PirExpr::Index { base, index, .. } = target
            && let PirExpr::Var(arr_name, _) = base.as_ref()
        {
            let idx_val = eval_expr(self, index, env, pc);
            if let Some(SymVal::Array(elems)) = env.get(arr_name).cloned() {
                let updated = update_array_elem(self, elems, &idx_val, &rhs);
                env.insert(arr_name.clone(), SymVal::Array(updated));
            }
        }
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
        (start, end): (&PirExpr, &PirExpr),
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
            let count = usize::try_from((e - s).max(0))
                .unwrap_or(self.unroll_bound)
                .min(self.unroll_bound);
            for step in 0..count {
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
            return;
        }
        self.exec_symbolic_for_range(var, (&s_val, &e_val), body, frame);
    }

    fn exec_symbolic_for_range(
        &mut self,
        var: &str,
        (s_val, e_val): (&SymVal, &SymVal),
        body: &[PirStmt],
        frame: &mut ExecFrame<'_>,
    ) {
        let (SymVal::Bv64 { term: s_term, .. }, SymVal::Bv64 { term: e_term, .. }) = (s_val, e_val)
        else {
            return;
        };
        for step in 0..self.unroll_bound {
            let offset = bv64_lit(i64::try_from(step).unwrap_or(0));
            let cur_term = self.def_tmp(
                SmtSort::Bv64 { signed: true },
                &format!("(bvadd {s_term} {offset})"),
            );
            let in_bounds = self.def_tmp(SmtSort::Bool, &format!("(bvslt {cur_term} {e_term})"));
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
        for _ in 0..self.unroll_bound {
            let raw = sym_val_as_bool(&eval_expr(self, cond, env, pc));
            let c = self.def_tmp(SmtSort::Bool, &raw);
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

    let logic = if ctx.uses_float { "QF_BVFP" } else { "QF_BV" };
    let mut base_body = String::new();
    base_body.push_str(&ctx.decls);
    base_body.push_str(&ctx.defs);
    for a in &ctx.assumptions {
        let _ = writeln!(base_body, "(assert {a})");
    }

    let has_checked_signed_arith = !ctx.overflow_checks.is_empty();
    let overflow_check_smt2 = if has_checked_signed_arith {
        let mut ovf = base_body.clone();
        let _ = writeln!(ovf, "(assert (or {} false))", ctx.overflow_checks.join(" "));
        Some(ovf)
    } else {
        None
    };

    let mut assertion_body = base_body;
    if ctx.assertions.is_empty() {
        assertion_body.push_str("(assert false)\n");
    } else {
        let _ = writeln!(
            assertion_body,
            "(assert (not (and {} true)))",
            ctx.assertions.join(" ")
        );
    }

    let mut smt2 = String::new();
    let _ = writeln!(smt2, "; PRPL SMT-LIB2 proof obligation: {}", prove.name);
    let _ = writeln!(smt2, "(set-logic {logic})");
    let _ = writeln!(smt2, "(set-option :produce-models true)");
    let _ = writeln!(smt2, "; @bound({bound}) loop unrolling");
    smt2.push_str(&assertion_body);
    smt2.push_str("(check-sat)\n(get-model)\n");

    SmtObligation {
        name: prove.name.clone(),
        obligation_count: ctx.obligation_count.max(1),
        unroll_bound: bound,
        smt2,
        overflow_check_smt2,
        assertion_check_smt2: assertion_body,
        vars: ctx.vars,
        uses_float: ctx.uses_float,
        has_checked_signed_arith,
    }
}

fn extract_any_call(expr: &PirExpr) -> Option<(Option<f64>, Option<f64>)> {
    match expr {
        PirExpr::Call { callee, .. } if callee == "any" => Some((None, None)),
        PirExpr::CheckRange { expr, lo, hi, .. } => {
            if matches!(expr.as_ref(), PirExpr::Call { callee, .. } if callee == "any") {
                Some((*lo, *hi))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn elem_name_to_sort(elem: &str) -> SmtSort {
    match elem {
        "float" | "f32" | "f64" => SmtSort::Float64,
        "bool" => SmtSort::Bool,
        "u8" | "u16" | "u32" | "u64" | "usize" => SmtSort::Bv64 { signed: false },
        _ => SmtSort::Bv64 { signed: true },
    }
}

fn field_to_sort(ty: &Ty, cty: Option<&str>) -> SmtSort {
    if let Some(c) = cty
        && (c.starts_with("uint") || c == "size_t")
    {
        return SmtSort::Bv64 { signed: false };
    }
    match ty {
        Ty::Float => SmtSort::Float64,
        Ty::Bool => SmtSort::Bool,
        _ => SmtSort::Bv64 { signed: true },
    }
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
    idx_val: &SymVal,
    rhs: &SymVal,
) -> Vec<SymVal> {
    if let SymVal::Bv64 {
        const_val: Some(i), ..
    } = idx_val
        && let Ok(u) = usize::try_from(*i)
        && u < elems.len()
    {
        elems[u] = rhs.clone();
        return elems;
    }
    if let SymVal::Bv64 { term, .. } = idx_val {
        for (i, elem) in elems.iter_mut().enumerate() {
            let eq = format!("(= {term} {})", bv64_lit(i64::try_from(i).unwrap_or(0)));
            *elem = merge_sym_val(ctx, &eq, rhs, elem);
        }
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
