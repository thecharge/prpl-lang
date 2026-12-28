#!/usr/bin/env bash
# Run all three formal verification suites from the repository root.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# Run the same Rust adapter against vendored Z3 and the installed or pinned cvc5.
adapter="$(cargo test --locked -p prpl-backend-smt --features external-cvc5 \
    --test arithmetic_queries --no-run --message-format=json | \
    jq -ers '[.[] | select(.target.name=="arithmetic_queries" and .executable!=null and (.features | index("external-cvc5"))) | .executable] | if length==1 then .[0] else error("Expected one solver test binary") end')"
test -x "$adapter"
"$adapter" --list --format terse | grep -Fx 'arithmetic_faults_are_in_the_standalone_query: test'
if command -v z3 >/dev/null && command -v cvc5 >/dev/null && command -v carcara >/dev/null; then
    "$adapter"
    python3 -B formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0
    for proof in \
        formal/smt/01_sq8_quantization_error_bound.smt2 \
        formal/smt/02_hypergraph_closure_monotonicity.smt2 \
        formal/smt/03_security_triage_fail_closed.smt2 \
        formal/smt/05_hgnn_diffusion_contraction.smt2 \
        formal/smt/06_fuzz_loop_coverage_monotonicity.smt2 \
        formal/smt/07_temporal_hed_vector_drift_metric.smt2 \
        formal/smt/08_causal_cut_sensitivity_bounds.smt2 \
        formal/smt/09_packed_csr_bijection_soundness.smt2 \
        formal/smt/10_evidence_lattice_fail_closed.smt2 \
        formal/smt/11_vector_interning_exact_equivalence.smt2 \
        formal/smt/12_proof_carrying_opt_soundness.smt2; do
        test "$(z3 "$proof" | head -n1)" = "unsat"
    done
    test "$(z3 formal/smt/04_similarity_non_soundness_counterexample.smt2 | head -n1)" = "sat"
else
    toolchain_image="$(docker/toolchain-image)"
    docker image inspect "$toolchain_image" >/dev/null
    docker run --rm --network none --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" \
        -v "$adapter:/solver-check:ro" "$toolchain_image" /solver-check
    docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -v "$root:/workspace:ro" "$toolchain_image" \
        python3 -B /workspace/formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0
    docker run --rm --label "io.prpl.release=${PRPL_RELEASE_ID:-standalone}" -v "$root:/workspace:ro" "$toolchain_image" \
        bash -c 'set -euo pipefail; for p in 01_sq8_quantization_error_bound 02_hypergraph_closure_monotonicity 03_security_triage_fail_closed 05_hgnn_diffusion_contraction 06_fuzz_loop_coverage_monotonicity 07_temporal_hed_vector_drift_metric 08_causal_cut_sensitivity_bounds 09_packed_csr_bijection_soundness 10_evidence_lattice_fail_closed 11_vector_interning_exact_equivalence 12_proof_carrying_opt_soundness; do test "$(z3 "/workspace/formal/smt/${p}.smt2" | head -n1)" = "unsat"; done; test "$(z3 /workspace/formal/smt/04_similarity_non_soundness_counterexample.smt2 | head -n1)" = "sat"'
fi

python3 -B formal/ir-val/validate_refinement.py
python3 -B formal/quint/verify_quint.py
