//! SMT-LIB2 formal verification backend for PRPL `prove` blocks (`Task 7.2`):
//! exact 64-bit bit-vectors (`S-VER-3`), IEEE 754 `Float64`, `@bound(n)` loop unrolling
//! (`S-VER-4`), zero-dependency built-in prover + optional `z3`/`cvc5` adapter,
//! and ≤20-word plain-English counterexample printer (`S-VER-5`).

pub mod smtlib;
pub mod solver;

pub use smtlib::{SmtObligation, bv64_lit, expr_to_smt2, lower_program_proofs, prove_unroll_bound};
pub use solver::{
    ProveOutcome, SolverKind, format_counterexample, prove_program, run_external_smt2,
};
