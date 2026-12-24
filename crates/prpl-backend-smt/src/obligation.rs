//! Make the standalone proof ask about the same failures as both solver adapters.
use crate::lower_pir::SmtCtx;
use crate::smtlib::SmtObligation;
use prpl_pir::PirProve;
use std::fmt::Write as _;

fn fault_query(base: &str, checks: &[String]) -> Option<String> {
    (!checks.is_empty()).then(|| format!("{base}(assert (or {} false))\n", checks.join(" ")))
}

pub(super) fn finish(ctx: SmtCtx<'_>, proof: &PirProve) -> SmtObligation {
    let name = &proof.name;
    let bound = ctx.unroll_bound;
    let logic = if ctx.uses_float { "QF_BVFP" } else { "QF_BV" };
    let mut base = ctx.decls;
    base.push_str(&ctx.defs);
    for assumption in &ctx.assumptions {
        let _ = writeln!(base, "(assert {assumption})");
    }
    let overflow_check_smt2 = fault_query(&base, &ctx.overflow_checks);
    let bound_check_smt2 = ctx
        .completed
        .as_ref()
        .map(|done| format!("{base}(assert (not {done}))\n"));
    let reachability_smt2 = if ctx.assertion_paths.iter().any(|path| path == "true") {
        None
    } else {
        fault_query(&base, &ctx.assertion_paths)
    };
    let zero_check_smt2 = fault_query(&base, &ctx.zero_checks);
    let assertion_failure = format!("(not (and {} true))", ctx.assertions.join(" "));
    let (assertion_check_smt2, combined) = if ctx.unsupported.is_some() || ctx.obligation_count == 0
    {
        let fail = "(assert true)\n".to_owned();
        (fail.clone(), fail)
    } else {
        let checks = ctx
            .zero_checks
            .iter()
            .chain(&ctx.overflow_checks)
            .cloned()
            .chain(ctx.completed.iter().map(|done| format!("(not {done})")))
            .collect::<Vec<_>>()
            .join(" ");
        (
            format!("{base}(assert {assertion_failure})\n"),
            format!("{base}(assert (or {checks} {assertion_failure} false))\n"),
        )
    };
    let label = name.escape_default();
    let smt2 = format!(
        "; PRPL SMT-LIB2 proof obligation: {label}\n(set-logic {logic})\n; @bound({bound}) loop unrolling\n{combined}(check-sat)\n"
    );
    SmtObligation {
        line: ctx.unsupported_line.unwrap_or(proof.line),
        assumptions_check_smt2: (!ctx.assumptions.is_empty()).then_some(base),
        bound_check_smt2,
        reachability_smt2,
        unsupported: ctx.unsupported,
        name: name.clone(),
        obligation_count: ctx.obligation_count,
        unroll_bound: bound,
        smt2,
        has_checked_signed_arith: overflow_check_smt2.is_some(),
        overflow_check_smt2,
        zero_check_smt2,
        assertion_check_smt2,
        vars: ctx.vars,
        uses_float: ctx.uses_float,
    }
}
