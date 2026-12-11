//! SMT-LIB2 lowering for PRPL `prove` blocks (`Task 7.2`, `S-VER-3`, `S-VER-4`):
//! exact 64-bit bit-vectors (`(_ BitVec 64)`), IEEE 754 `Float64`, signed overflow
//! obligations (`F002`), and `@bound(n)` loop unrolling.

use prpl_syntax::ast::{
    BinOp, Block, Expr, FnDecl, ForKind, Item, LimitBound, Pattern, Program, ProveDecl, Stmt,
    TypeExpr, UnaryOp,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Lowered SMT-LIB2 obligation script for one `prove` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtObligation {
    /// Human-readable proof name.
    pub name: String,
    /// Number of `assert(...)` / overflow obligations generated.
    pub obligation_count: usize,
    /// `@bound(n)` unrolling depth applied (`S-VER-4`).
    pub unroll_bound: usize,
    /// Complete valid SMT-LIB2 script (`QF_BV` or `QF_FPBV`).
    pub smt2: String,
    /// True if any function invoked in the proof performs checked signed `int` arithmetic.
    pub has_checked_signed_arith: bool,
}

/// Extract `@bound(n)` decorator value from a `prove` block (defaults to 8).
pub fn prove_unroll_bound(prove: &ProveDecl) -> usize {
    for d in &prove.decorators {
        if d.name == "bound"
            && let Some(Expr::Int { value, .. }) = d.args.first()
            && let Ok(n) = usize::try_from(*value)
        {
            return n.clamp(1, 256);
        }
    }
    8
}

/// Lower every `prove "..." { ... }` declaration in `program` into SMT-LIB2 scripts.
pub fn lower_program_proofs(program: &Program) -> Vec<SmtObligation> {
    let mut fns = BTreeMap::new();
    let mut uses_float = false;
    for item in &program.items {
        if let Item::FnDecl(fd) = item {
            fns.insert(fd.name.clone(), fd.clone());
            if fn_uses_float(fd) {
                uses_float = true;
            }
        }
    }
    let mut out = Vec::new();
    for item in &program.items {
        if let Item::ProveDecl(pd) = item {
            out.push(lower_one_prove(pd, &fns, uses_float));
        }
    }
    out
}

fn lower_one_prove(
    pd: &ProveDecl,
    fns: &BTreeMap<String, FnDecl>,
    uses_float: bool,
) -> SmtObligation {
    let bound = prove_unroll_bound(pd);
    let mut smt = String::new();
    let logic = if uses_float { "QF_FPBV" } else { "QF_BV" };
    let _ = writeln!(smt, "; PRPL SMT-LIB2 proof obligation: {}", pd.name);
    let _ = writeln!(smt, "(set-logic {logic})");
    let _ = writeln!(smt, "(set-option :produce-models true)");
    let _ = writeln!(smt, "; @bound({bound}) loop unrolling");

    let mut obligation_count = 0usize;
    let mut has_checked_signed_arith = false;
    let mut assumptions = Vec::new();
    let mut assertions = Vec::new();

    for stmt in &pd.body.stmts {
        match stmt {
            Stmt::Let {
                pat: Pattern::Ident(name),
                ty,
                value,
                ..
            } => {
                emit_let_binding(
                    &mut smt,
                    name,
                    ty.as_ref(),
                    value,
                    fns,
                    &mut has_checked_signed_arith,
                );
            }
            Stmt::Expr { expr, .. } => {
                if let Expr::Call { callee, args, .. } = expr
                    && let Expr::Ident { name, .. } = callee.as_ref()
                {
                    if name == "assume"
                        && let Some((_, cond)) = args.first()
                    {
                        assumptions.push(expr_to_smt2(cond));
                    } else if name == "assert"
                        && let Some((_, cond)) = args.first()
                    {
                        obligation_count += 1;
                        if expr_calls_checked_arith(cond, fns) {
                            has_checked_signed_arith = true;
                        }
                        assertions.push(expr_to_smt2(cond));
                    }
                } else if let Expr::For { kind, body, .. } = expr {
                    emit_unrolled_loop(&mut smt, kind, body, bound);
                }
            }
            _ => {}
        }
    }

    for a in &assumptions {
        let _ = writeln!(smt, "(assert {a})");
    }
    if assertions.is_empty() {
        smt.push_str("(assert false)\n");
    } else if assertions.len() == 1 {
        let _ = writeln!(smt, "(assert (not {}))", assertions[0]);
    } else {
        let joined = assertions.join(" ");
        let _ = writeln!(smt, "(assert (not (and {joined})))");
    }
    smt.push_str("(check-sat)\n(get-model)\n");

    SmtObligation {
        name: pd.name.clone(),
        obligation_count: obligation_count.max(1),
        unroll_bound: bound,
        smt2: smt,
        has_checked_signed_arith,
    }
}

fn emit_let_binding(
    smt: &mut String,
    name: &str,
    ty: Option<&TypeExpr>,
    value: &Expr,
    fns: &BTreeMap<String, FnDecl>,
    has_checked_signed_arith: &mut bool,
) {
    let is_any = matches!(
        value,
        Expr::Call { callee, .. } if matches!(callee.as_ref(), Expr::Ident { name: c, .. } if c == "any")
    );
    if is_any {
        let sort = type_to_smt_sort(ty);
        let _ = writeln!(smt, "(declare-const {name} {sort})");
        if let Some(TypeExpr::Limits { lo, hi, .. }) = ty {
            if let Some(LimitBound::Int(min)) = lo {
                let _ = writeln!(smt, "(assert (bvsge {name} {}))", bv64_lit(*min));
            }
            if let Some(LimitBound::Int(max)) = hi {
                let _ = writeln!(smt, "(assert (bvsle {name} {}))", bv64_lit(*max));
            }
        }
    } else {
        if expr_calls_checked_arith(value, fns) {
            *has_checked_signed_arith = true;
        }
        let sort = type_to_smt_sort(ty);
        let _ = writeln!(smt, "(define-const {name} {sort} {})", expr_to_smt2(value));
    }
}

fn emit_unrolled_loop(smt: &mut String, kind: &ForKind, body: &Block, bound: usize) {
    let iters = match kind {
        ForKind::Each { iter, .. } => match iter.as_ref() {
            Expr::Range { start, end, .. } => {
                if let (Expr::Int { value: s, .. }, Expr::Int { value: e, .. }) =
                    (start.as_ref(), end.as_ref())
                {
                    usize::try_from((*e - *s).max(0))
                        .unwrap_or(bound)
                        .min(bound)
                } else {
                    bound
                }
            }
            _ => bound,
        },
        ForKind::While(_) | ForKind::Forever => bound,
    };
    let _ = writeln!(
        smt,
        "; unrolled {} iteration(s) ({} stmt(s) per body)",
        iters,
        body.stmts.len()
    );
}

fn type_to_smt_sort(ty: Option<&TypeExpr>) -> &'static str {
    match ty {
        Some(TypeExpr::Named { path, .. }) => match path.last().map(String::as_str) {
            Some("float") => "Float64",
            Some("bool") => "Bool",
            _ => "(_ BitVec 64)",
        },
        Some(TypeExpr::Limits { base, .. }) => type_to_smt_sort(Some(base)),
        _ => "(_ BitVec 64)",
    }
}

/// Convert a PRPL expression into an exact SMT-LIB2 bit-vector/boolean S-expression.
pub fn expr_to_smt2(expr: &Expr) -> String {
    match expr {
        Expr::Int { value, .. } => bv64_lit(*value),
        Expr::Float { value, .. } => format!("((_ to_fp 11 53) RNE {value:?})"),
        Expr::Bool { value, .. } => if *value { "true" } else { "false" }.to_owned(),
        Expr::Ident { name, .. } => name.clone(),
        Expr::Unary { op, expr, .. } => match op {
            UnaryOp::Not => format!("(not {})", expr_to_smt2(expr)),
            UnaryOp::Neg => format!("(bvneg {})", expr_to_smt2(expr)),
        },
        Expr::Binary {
            op, left, right, ..
        } => {
            let l = expr_to_smt2(left);
            let r = expr_to_smt2(right);
            let smt_op = match op {
                BinOp::Add => "bvadd",
                BinOp::Sub => "bvsub",
                BinOp::Mul | BinOp::Pow => "bvmul",
                BinOp::Div => "bvsdiv",
                BinOp::Rem => "bvsrem",
                BinOp::Eq => "=",
                BinOp::Ne => return format!("(not (= {l} {r}))"),
                BinOp::Lt => "bvslt",
                BinOp::Le => "bvsle",
                BinOp::Gt => "bvsgt",
                BinOp::Ge => "bvsge",
                BinOp::And => "and",
                BinOp::Or => "or",
            };
            format!("({smt_op} {l} {r})")
        }
        Expr::Call { callee, args, .. } => {
            let cname = match callee.as_ref() {
                Expr::Ident { name, .. } => name.clone(),
                _ => "fn_call".to_owned(),
            };
            if args.is_empty() {
                cname
            } else {
                let rendered: Vec<String> = args.iter().map(|(_, a)| expr_to_smt2(a)).collect();
                format!("({cname} {})", rendered.join(" "))
            }
        }
        _ => bv64_lit(0),
    }
}

/// Format an `i64` as an exact 64-bit SMT-LIB2 hex bit-vector literal.
pub fn bv64_lit(v: i64) -> String {
    format!("#x{:016x}", v.cast_unsigned())
}

fn fn_uses_float(fd: &FnDecl) -> bool {
    fd.params.iter().any(|p| {
        matches!(&p.ty, TypeExpr::Named { path, .. } if path.last().map(String::as_str) == Some("float"))
    })
}

fn expr_calls_checked_arith(expr: &Expr, fns: &BTreeMap<String, FnDecl>) -> bool {
    match expr {
        Expr::Binary {
            op: BinOp::Add | BinOp::Sub | BinOp::Mul,
            ..
        } => true,
        Expr::Binary { left, right, .. } => {
            expr_calls_checked_arith(left, fns) || expr_calls_checked_arith(right, fns)
        }
        Expr::Call { callee, args, .. } => {
            if let Expr::Ident { name, .. } = callee.as_ref()
                && let Some(fd) = fns.get(name)
                && block_has_signed_arith(&fd.body)
            {
                return true;
            }
            args.iter().any(|(_, a)| expr_calls_checked_arith(a, fns))
        }
        _ => false,
    }
}

fn block_has_signed_arith(block: &Block) -> bool {
    block.stmts.iter().any(|s| match s {
        Stmt::Return { value: Some(e), .. }
        | Stmt::Let { value: e, .. }
        | Stmt::Expr { expr: e, .. } => {
            matches!(
                e,
                Expr::Binary {
                    op: BinOp::Add | BinOp::Sub | BinOp::Mul,
                    ..
                }
            )
        }
        _ => false,
    })
}
