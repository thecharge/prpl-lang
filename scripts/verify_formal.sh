#!/usr/bin/env bash
# Run all formal verification suites concurrently from the repository root.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

log_dir="$(mktemp -d)"
trap 'rm -rf "$log_dir"' EXIT

has_local_solvers=0
command -v z3 >/dev/null && command -v cvc5 >/dev/null && command -v carcara >/dev/null && has_local_solvers=1
has_local_quint=0
command -v quint >/dev/null && command -v java >/dev/null && has_local_quint=1

toolchain_image="${TOOLCHAIN_IMAGE:-}"
if (( !has_local_solvers || !has_local_quint )); then
    toolchain_image="$(docker/toolchain-image)"
    docker image inspect "$toolchain_image" >/dev/null
fi
release_label="io.prpl.release=${PRPL_RELEASE_ID:-standalone}"

run_stage_adapter() {
    local adapter
    adapter="$(cargo test --locked -p prpl-backend-smt --features external-cvc5 \
        --test arithmetic_queries --no-run --message-format=json | \
        jq -ers '[.[] | select(.target.name=="arithmetic_queries" and .executable!=null and (.features | index("external-cvc5"))) | .executable] | if length==1 then .[0] else error("Expected one solver test binary") end')"
    test -x "$adapter"
    "$adapter" --list --format terse | grep -Fx 'arithmetic_faults_are_in_the_standalone_query: test'
    if (( has_local_solvers )); then
        "$adapter"
    else
        docker run --rm --network none --label "$release_label" \
            -v "$adapter:/solver-check:ro" "$toolchain_image" /solver-check
    fi
}

run_stage_alethe() {
    if (( has_local_solvers )); then
        python3 -B formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0
    else
        docker run --rm --label "$release_label" -v "$root:/workspace:ro" "$toolchain_image" \
            python3 -B /workspace/formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0
    fi
}

smt18_manifest() {
    printf '%s\n' \
        "unsat 01_sq8_quantization_error_bound" \
        "unsat 02_hypergraph_closure_monotonicity" \
        "unsat 03_security_triage_fail_closed" \
        "sat 04_similarity_non_soundness_counterexample" \
        "unsat 05_hgnn_diffusion_contraction" \
        "unsat 06_fuzz_loop_coverage_monotonicity" \
        "unsat 07_temporal_hed_vector_drift_metric" \
        "unsat 08_causal_cut_sensitivity_bounds" \
        "unsat 09_packed_csr_bijection_soundness" \
        "unsat 10_evidence_lattice_fail_closed" \
        "unsat 11_vector_interning_exact_equivalence" \
        "unsat 12_proof_carrying_opt_soundness" \
        "unsat 13_path_confinement_soundness" \
        "unsat 14_math_ieee754_bounds" \
        "unsat 15_iso_mod97_and_semver_order" \
        "unsat 16_async_reactor_safety" \
        "unsat 17_http_url_header_injection" \
        "unsat 18_cert_chain_and_expiry_soundness" \
        "unsat 19_unified_multi_domain_analysis_soundness" \
        "unsat 20_sqlite_keyset_and_blob_range_soundness" \
        "unsat 21_graph_migration_and_snapshot_soundness"
}

run_stage_smt18() {
    local jobs="${PRPL_SMT_JOBS:-8}"
    if (( has_local_solvers )); then
        smt18_manifest | xargs -P "$jobs" -n 2 bash -c '
            set -euo pipefail
            want="$1"; name="$2"
            got="$(z3 "formal/smt/${name}.smt2" | awk 'NR==1{print}')"
            test "$got" = "$want" || { echo "FAIL: ${name}.smt2 got \"$got\", want \"$want\"" >&2; exit 1; }
        ' _
    else
        smt18_manifest | docker run --rm -i --network none --label "$release_label" \
            -v "$root:/workspace:ro" "$toolchain_image" \
            xargs -P "$jobs" -n 2 bash -c '
                set -euo pipefail
                want="$1"; name="$2"
                got="$(z3 "/workspace/formal/smt/${name}.smt2" | awk 'NR==1{print}')"
                test "$got" = "$want" || { echo "FAIL: ${name}.smt2 got \"$got\", want \"$want\"" >&2; exit 1; }
            ' _
    fi
    echo "Z3 21/21 SMT-LIB2 proofs verified in parallel."
}

run_stage_async_reactor() {
    if (( has_local_quint )); then
        quint typecheck "$root/formal/quint/async_reactor.qnt"
        quint test --main=prpl_async_reactor "$root/formal/quint/async_reactor.qnt"
        quint verify --main=prpl_async_reactor --invariant=inv_all --max-steps=8 --verbosity=1 \
            "$root/formal/quint/async_reactor.qnt" | grep -F '[ok] No violation found'
    else
        docker run --rm --network none --label "$release_label" \
            -v "$root:/workspace:ro" "$toolchain_image" \
            bash -c 'set -euo pipefail; cd /tmp; quint typecheck /workspace/formal/quint/async_reactor.qnt; quint test --main=prpl_async_reactor /workspace/formal/quint/async_reactor.qnt; quint verify --main=prpl_async_reactor --invariant=inv_all --max-steps=8 --verbosity=1 /workspace/formal/quint/async_reactor.qnt | grep -F "[ok] No violation found"'
    fi
}

run_stage_adapter >"$log_dir/adapter.log" 2>&1 & pid_adapter=$!
run_stage_alethe >"$log_dir/alethe.log" 2>&1 & pid_alethe=$!
run_stage_smt18 >"$log_dir/smt18.log" 2>&1 & pid_smt18=$!
python3 -B formal/ir-val/validate_refinement.py >"$log_dir/alive2.log" 2>&1 & pid_alive2=$!
python3 -B formal/quint/verify_quint.py >"$log_dir/quint.log" 2>&1 & pid_quint=$!
run_stage_async_reactor >"$log_dir/async_reactor.log" 2>&1 & pid_async=$!

stages=(adapter alethe smt18 alive2 quint async_reactor)
pids=("$pid_adapter" "$pid_alethe" "$pid_smt18" "$pid_alive2" "$pid_quint" "$pid_async")
status=0
for i in "${!stages[@]}"; do
    name="${stages[$i]}"
    rc=0
    wait "${pids[$i]}" || rc=$?
    if (( rc != 0 )); then
        echo "=== FAILED formal stage: $name (exit $rc) ===" >&2
        cat "$log_dir/$name.log" >&2
        status=1
    else
        cat "$log_dir/$name.log"
    fi
done
exit "$status"
