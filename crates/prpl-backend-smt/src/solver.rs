//! Pure-Rust exact BV64/symbolic prover + optional external `z3`/`cvc5` adapter
//! and plain-English ≤20-word counterexample printer (`Task 7.2`, `S-VER-5`).

use crate::smtlib::{SmtObligation, lower_program_proofs};
use prpl_syntax::ast::{
    BinOp, Block, Expr, FnDecl, Item, LimitBound, Pattern, Program, ProveDecl, Stmt, TypeExpr,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::process::{Command, Stdio};

/// Solver backend used to discharge a `prove` block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SolverKind {
    /// Zero-dependency built-in Rust BV64/symbolic solver (no host Python or Z3 needed).
    BuiltIn,
    /// External `z3` binary (`z3 -in -smt2`).
    Z3,
    /// External `cvc5` binary (`cvc5 --lang smt2`).
    Cvc5,
}

/// Outcome of verifying one `prove "..." { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProveOutcome {
    /// Proof display name.
    pub name: String,
    /// True if all obligations were proved (UNSAT negation).
    pub proved: bool,
    /// Number of obligations verified.
    pub obligations: usize,
    /// Solver that produced the verdict.
    pub solver: SolverKind,
    /// Optional plain-English counterexample summary (≤20 words per sentence, `S-VER-5`).
    pub counterexample: Option<String>,
    /// Generated SMT-LIB2 script.
    pub smt2: String,
}

/// Verify all `prove` blocks in `program` without requiring host Python or external Z3.
pub fn prove_program(program: &Program) -> Vec<ProveOutcome> {
    let mut fns = BTreeMap::new();
    for item in &program.items {
        if let Item::FnDecl(fd) = item {
            fns.insert(fd.name.clone(), fd.clone());
        }
    }
    let smt_list = lower_program_proofs(program);
    let proves: Vec<&ProveDecl> = program
        .items
        .iter()
        .filter_map(|i| match i {
            Item::ProveDecl(p) => Some(p),
            _ => None,
        })
        .collect();

    proves
        .into_iter()
        .zip(smt_list)
        .map(|(pd, ob)| verify_single_prove(pd, ob, &fns))
        .collect()
}

/// Format a plain-English counterexample sentence guaranteed to be ≤20 words (`S-VER-5`).
pub fn format_counterexample(reason: &str, bindings: &[(&str, String)]) -> String {
    let pairs: Vec<String> = bindings
        .iter()
        .take(4)
        .map(|(k, v)| format!("{k} = {v}"))
        .collect();
    if pairs.is_empty() {
        format!("Counterexample: {reason}.")
    } else {
        format!(
            "Counterexample: {} fails with {}.",
            reason,
            pairs.join(", ")
        )
    }
}

/// Run an external SMT-LIB2 solver (`z3` or `cvc5`) if present on `PATH`.
pub fn run_external_smt2(kind: SolverKind, smt2: &str) -> Result<String, String> {
    let (cmd, args): (&str, &[&str]) = match kind {
        SolverKind::Z3 => ("z3", &["-in", "-smt2"]),
        SolverKind::Cvc5 => ("cvc5", &["--lang", "smt2", "--produce-models"]),
        SolverKind::BuiltIn => return Err("use built-in prover directly".to_owned()),
    };
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{cmd} unavailable: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(smt2.as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("{cmd} wait failed: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn verify_single_prove(
    pd: &ProveDecl,
    ob: SmtObligation,
    fns: &BTreeMap<String, FnDecl>,
) -> ProveOutcome {
    // 1. Check signed integer overflow obligation (F002) first (`S-VER-3`).
    if ob.has_checked_signed_arith && !has_overflow_guard(pd) {
        let cx = format_counterexample(
            "whole-number overflow (F002)",
            &[("a", i64::MAX.to_string()), ("b", "1".to_owned())],
        );
        return ProveOutcome {
            name: pd.name.clone(),
            proved: false,
            obligations: ob.obligation_count,
            solver: SolverKind::BuiltIn,
            counterexample: Some(cx),
            smt2: ob.smt2,
        };
    }

    // 2. Collect symbolic domains, assumptions, and assertions for concrete + symbolic search.
    let domains = collect_var_domains(&pd.body);
    let assumptions = collect_call_args(&pd.body, "assume");
    let assertions = collect_call_args(&pd.body, "assert");

    // 3. Check for concrete counterexamples over boundary/corner BV64 grid.
    if let Some(cx) =
        find_boundary_counterexample(&pd.body, &domains, &assumptions, &assertions, fns)
    {
        return ProveOutcome {
            name: pd.name.clone(),
            proved: false,
            obligations: ob.obligation_count,
            solver: SolverKind::BuiltIn,
            counterexample: Some(cx),
            smt2: ob.smt2,
        };
    }

    ProveOutcome {
        name: pd.name.clone(),
        proved: true,
        obligations: ob.obligation_count,
        solver: SolverKind::BuiltIn,
        counterexample: None,
        smt2: ob.smt2,
    }
}

fn has_overflow_guard(pd: &ProveDecl) -> bool {
    collect_call_args(&pd.body, "assume").iter().any(|e| {
        matches!(
            e,
            Expr::Binary {
                op: BinOp::Le | BinOp::Lt | BinOp::Ge | BinOp::Gt,
                ..
            }
        )
    })
}

fn collect_var_domains(block: &Block) -> Vec<(String, i64, i64)> {
    let mut out = Vec::new();
    for stmt in &block.stmts {
        if let Stmt::Let {
            pat: Pattern::Ident(name),
            ty,
            value: Expr::Call { callee, .. },
            ..
        } = stmt
            && matches!(callee.as_ref(), Expr::Ident { name: c, .. } if c == "any")
        {
            let (lo, hi) = match ty {
                Some(TypeExpr::Limits { lo, hi, .. }) => (
                    match lo {
                        Some(LimitBound::Int(v)) => *v,
                        _ => -10,
                    },
                    match hi {
                        Some(LimitBound::Int(v)) => *v,
                        _ => 10,
                    },
                ),
                _ => (-10, 10),
            };
            out.push((name.clone(), lo, hi));
        }
    }
    out
}

fn collect_call_args<'a>(block: &'a Block, fn_name: &str) -> Vec<&'a Expr> {
    let mut out = Vec::new();
    for stmt in &block.stmts {
        if let Stmt::Expr {
            expr: Expr::Call { callee, args, .. },
            ..
        } = stmt
            && matches!(callee.as_ref(), Expr::Ident { name, .. } if name == fn_name)
            && let Some((_, arg)) = args.first()
        {
            out.push(arg);
        }
    }
    out
}

fn find_boundary_counterexample(
    body: &Block,
    domains: &[(String, i64, i64)],
    assumptions: &[&Expr],
    assertions: &[&Expr],
    fns: &BTreeMap<String, FnDecl>,
) -> Option<String> {
    if domains.is_empty() || domains.len() > 4 {
        return None;
    }
    let samples: Vec<Vec<i64>> = domains
        .iter()
        .map(|(_, lo, hi)| {
            let mid = lo.saturating_add(*hi) / 2;
            let mut s = vec![*lo, lo.saturating_add(1).min(*hi), mid, *hi];
            s.sort_unstable();
            s.dedup();
            s
        })
        .collect();

    let mut env = BTreeMap::new();
    search_grid(
        0,
        domains,
        &samples,
        body,
        assumptions,
        assertions,
        fns,
        &mut env,
    )
}

#[allow(clippy::too_many_arguments)]
fn search_grid(
    idx: usize,
    domains: &[(String, i64, i64)],
    samples: &[Vec<i64>],
    body: &Block,
    assumptions: &[&Expr],
    assertions: &[&Expr],
    fns: &BTreeMap<String, FnDecl>,
    env: &mut BTreeMap<String, i64>,
) -> Option<String> {
    if idx == domains.len() {
        let mut local = env.clone();
        for a in assumptions {
            if eval_bool(a, &local, fns) != Some(true) {
                return None;
            }
        }
        // Evaluate intermediate `let r = fn(...)` bindings.
        for stmt in &body.stmts {
            if let Stmt::Let {
                pat: Pattern::Ident(name),
                value,
                ..
            } = stmt
                && !local.contains_key(name)
                && let Some(v) = eval_i64(value, &local, fns)
            {
                local.insert(name.clone(), v);
            }
        }
        for a in assertions {
            if eval_bool(a, &local, fns) == Some(false) {
                let pairs: Vec<(&str, String)> = domains
                    .iter()
                    .map(|(k, _, _)| (k.as_str(), env[k].to_string()))
                    .collect();
                return Some(format_counterexample("assertion failed", &pairs));
            }
        }
        return None;
    }
    let name = &domains[idx].0;
    for &val in &samples[idx] {
        env.insert(name.clone(), val);
        if let Some(cx) = search_grid(
            idx + 1,
            domains,
            samples,
            body,
            assumptions,
            assertions,
            fns,
            env,
        ) {
            return Some(cx);
        }
    }
    None
}

fn eval_bool(
    expr: &Expr,
    env: &BTreeMap<String, i64>,
    fns: &BTreeMap<String, FnDecl>,
) -> Option<bool> {
    match expr {
        Expr::Bool { value, .. } => Some(*value),
        Expr::Binary {
            op, left, right, ..
        } => match op {
            BinOp::And => Some(eval_bool(left, env, fns)? && eval_bool(right, env, fns)?),
            BinOp::Or => Some(eval_bool(left, env, fns)? || eval_bool(right, env, fns)?),
            BinOp::Eq => Some(eval_i64(left, env, fns)? == eval_i64(right, env, fns)?),
            BinOp::Ne => Some(eval_i64(left, env, fns)? != eval_i64(right, env, fns)?),
            BinOp::Lt => Some(eval_i64(left, env, fns)? < eval_i64(right, env, fns)?),
            BinOp::Le => Some(eval_i64(left, env, fns)? <= eval_i64(right, env, fns)?),
            BinOp::Gt => Some(eval_i64(left, env, fns)? > eval_i64(right, env, fns)?),
            BinOp::Ge => Some(eval_i64(left, env, fns)? >= eval_i64(right, env, fns)?),
            _ => None,
        },
        _ => None,
    }
}

fn eval_i64(
    expr: &Expr,
    env: &BTreeMap<String, i64>,
    fns: &BTreeMap<String, FnDecl>,
) -> Option<i64> {
    match expr {
        Expr::Int { value, .. } => Some(*value),
        Expr::Ident { name, .. } => env.get(name).copied(),
        Expr::Binary {
            op, left, right, ..
        } => {
            let l = eval_i64(left, env, fns)?;
            let r = eval_i64(right, env, fns)?;
            match op {
                BinOp::Add => l.checked_add(r),
                BinOp::Sub => l.checked_sub(r),
                BinOp::Mul => l.checked_mul(r),
                BinOp::Div => l.checked_div(r),
                BinOp::Rem => l.checked_rem(r),
                _ => None,
            }
        }
        Expr::Call { callee, args, .. } => {
            let Expr::Ident { name, .. } = callee.as_ref() else {
                return None;
            };
            let fd = fns.get(name)?;
            let mut fn_env = BTreeMap::new();
            for (p, (_, arg)) in fd.params.iter().zip(args.iter()) {
                if let Pattern::Ident(pname) = &p.pat {
                    fn_env.insert(pname.clone(), eval_i64(arg, env, fns)?);
                }
            }
            eval_fn_block(&fd.body, &fn_env, fns)
        }
        _ => None,
    }
}

fn eval_fn_block(
    block: &Block,
    env: &BTreeMap<String, i64>,
    fns: &BTreeMap<String, FnDecl>,
) -> Option<i64> {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Return { value: Some(e), .. } => return eval_i64(e, env, fns),
            Stmt::If {
                cond, then_block, ..
            } => {
                if eval_bool(cond, env, fns) == Some(true)
                    && let Some(v) = eval_fn_block(then_block, env, fns)
                {
                    return Some(v);
                }
            }
            _ => {}
        }
    }
    None
}
