//! SMT-LIB2 formal verification backend for PRPL `prove` blocks (`Task 7.2`):
//! PIR lowering to exact 64-bit bit-vectors (`S-VER-3`), IEEE 754 `Float64`,
//! `@bound(n)` loop unrolling (`S-VER-4`), statically linked vendored MIT `z3`
//! and optional BSD `cvc5` adapter, with ≤20-word plain-English counterexample
//! formatting (`S-VER-5`).

mod inputs;
pub(crate) mod lower_expr;
pub(crate) mod lower_pir;
mod obligation;
mod paths;
mod power;
pub mod smtlib;
pub mod solver;
pub mod superopt;
pub mod validate;

pub use smtlib::{
    SmtObligation, SmtSort, SmtVarInfo, bv64_lit, expr_to_smt2, fp64_lit, lower_pir_proofs,
    lower_program_proofs, prove_unroll_bound,
};
pub use solver::{
    ProofStatus, ProveOutcome, SolverKind, format_counterexample, prove_obligation_with_cvc5,
    prove_obligation_with_z3, prove_pir_module, prove_program, run_external_smt2,
};
pub use superopt::{SuperOp, SuperoptKernel, SynthInsn, VerifiedProgram, superoptimize};
pub use validate::{ValidationResult, validate_fn_refinement, verify_fn_contracts};
