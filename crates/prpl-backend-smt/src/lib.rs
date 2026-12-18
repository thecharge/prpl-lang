//! SMT-LIB2 formal verification backend for PRPL `prove` blocks (`Task 7.2`):
//! PIR lowering to exact 64-bit bit-vectors (`S-VER-3`), IEEE 754 `Float64`,
//! `@bound(n)` loop unrolling (`S-VER-4`), statically linked vendored MIT `z3`
//! and optional BSD `cvc5` adapter, with ≤20-word plain-English counterexample
//! formatting (`S-VER-5`).

pub(crate) mod lower_expr;
pub(crate) mod lower_pir;
mod obligation;
mod power;
pub mod smtlib;
pub mod solver;

pub use smtlib::{
    SmtObligation, SmtSort, SmtVarInfo, bv64_lit, expr_to_smt2, fp64_lit, lower_pir_proofs,
    lower_program_proofs, prove_unroll_bound,
};
pub use solver::{
    ProveOutcome, SolverKind, format_counterexample, prove_obligation_with_cvc5,
    prove_obligation_with_z3, prove_pir_module, prove_program, run_external_smt2,
};
