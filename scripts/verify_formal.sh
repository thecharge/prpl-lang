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
    local out_file="$log_dir/alethe.raw.log"
    local start_ns end_ns elapsed rc=0
    start_ns="$(date +%s%N)"
    if (( has_local_solvers )); then
        python3 -B formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0 >"$out_file" 2>&1 || rc=$?
    else
        docker run --rm --label "$release_label" -v "$root:/workspace:ro" "$toolchain_image" \
            python3 -B /workspace/formal/smt-alethe/verify.py --require-solvers --max-seconds 5.0 >"$out_file" 2>&1 || rc=$?
    fi
    end_ns="$(date +%s%N)"
    elapsed="$(awk -v s="$start_ns" -v e="$end_ns" 'BEGIN { printf "%.2f", (e - s) / 1000000000 }')"
    cat "$out_file"
    if (( rc == 0 )); then
        echo "[alethe] logical=PASS timing=PASS elapsed=${elapsed}s budget=5.00s (isolated)"
    elif grep -q 'exceeds budget of' "$out_file"; then
        echo "[alethe] logical=PASS timing=FAIL elapsed=${elapsed}s budget=5.00s (isolated)" >&2
    else
        echo "[alethe] logical=FAIL timing=N/A elapsed=${elapsed}s budget=5.00s (isolated)" >&2
    fi
    return "$rc"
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
        "unsat 21_graph_migration_and_snapshot_soundness" \
        "unsat 22_bidir_search_and_tiered_o1" \
        "unsat 23_centered_cosine_gbdt_relu_norm" \
        "unsat 24_cluster_layout_and_debt_modularity" \
        "unsat 25_fastrange_roaring_eisel_lemire_sq8" \
        "unsat opt_hoist" \
        "unsat http_ws_bounds"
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
    echo "Z3 27/27 SMT-LIB2 proofs verified in parallel."
}

run_smt_manifest() {
    local suite_dir="$1"
    local expect_unsat="$2"
    local expect_sat="$3"
    local label="$4"
    local jobs="${PRPL_SMT_JOBS:-8}"
    local manifest_lines
    manifest_lines="$(python3 -B -c '
import json, pathlib, sys
d = pathlib.Path(sys.argv[1])
want_u, want_s = int(sys.argv[2]), int(sys.argv[3])
entries = json.loads((d / "manifest.json").read_text(encoding="utf-8"))
u = sum(1 for e in entries if e["expected"] == "unsat")
s = sum(1 for e in entries if e["expected"] == "sat")
assert u == want_u and s == want_s and u + s == len(entries), (u, s, len(entries))
for e in entries:
    print(e["expected"], str(d / e["file"]))
up = d / "upstream"
if up.is_dir():
    files = sorted(up.glob("*.smt2"))
    assert len(files) == 15, f"expected 15 upstream proofs, got {len(files)}"
    for p in files:
        exp = "sat" if p.name.startswith("04_") else "unsat"
        print(exp, str(p))
' "$suite_dir" "$expect_unsat" "$expect_sat")"
    if (( has_local_solvers )); then
        printf '%s\n' "$manifest_lines" | xargs -P "$jobs" -n 2 bash -c '
            set -euo pipefail
            want="$1"; path="$2"
            got="$(z3 "$path" | awk "/^(sat|unsat|unknown)$/{print; exit}")"
            test "$got" = "$want" || { echo "FAIL: ${path} got \"$got\", want \"$want\"" >&2; exit 1; }
        ' _
    else
        printf '%s\n' "$manifest_lines" | docker run --rm -i --network none --label "$release_label" \
            -v "$root:/workspace:ro" "$toolchain_image" \
            xargs -P "$jobs" -n 2 bash -c '
                set -euo pipefail
                want="$1"; path="$2"
                got="$(z3 "/workspace/${path}" | awk "/^(sat|unsat|unknown)$/{print; exit}")"
                test "$got" = "$want" || { echo "FAIL: ${path} got \"$got\", want \"$want\"" >&2; exit 1; }
            ' _
    fi
    echo "$label"
}

run_stage_smt_systems_primitives() {
    run_smt_manifest "formal/smt/systems_primitives" 51 4 \
        "Z3 systems_primitives: 55/55 SMT-LIB2 obligations verified (51/51 UNSAT, 4/4 SAT)."
}

run_stage_smt_hypergraph_compiler() {
    run_smt_manifest "formal/smt/hypergraph_compiler" 25 7 \
        "Z3 hypergraph_compiler: 47/47 SMT-LIB2 obligations verified (25/25 UNSAT, 7/7 SAT Annex H + 15/15 upstream HyperVec replay)."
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

run_stage_sqlite_hypergraph_formal() {
    if (( has_local_solvers )); then
        local out
        out="$(z3 -smt2 "$root/formal/z3/sqlite_hypergraph_proofs.smt2")"
        test "$(printf '%s\n' "$out" | grep -c '^unsat$')" -eq 5 || { echo "FAIL: sqlite_hypergraph_proofs.smt2: $out" >&2; exit 1; }
    else
        docker run --rm --network none --label "$release_label" \
            -v "$root:/workspace:ro" "$toolchain_image" \
            bash -c 'set -euo pipefail; out="$(z3 -smt2 /workspace/formal/z3/sqlite_hypergraph_proofs.smt2)"; test "$(printf "%s\n" "$out" | grep -c "^unsat$")" -eq 5'
    fi
    if (( has_local_quint )); then
        quint typecheck "$root/formal/quint/sqlite_wal_csr_sync.qnt"
        quint test --main=sqlite_wal_csr_sync "$root/formal/quint/sqlite_wal_csr_sync.qnt"
        quint verify --main=sqlite_wal_csr_sync --invariant=inv_all --max-steps=8 --verbosity=1 \
            "$root/formal/quint/sqlite_wal_csr_sync.qnt" | grep -F '[ok] No violation found'
    else
        docker run --rm --network none --label "$release_label" \
            -v "$root:/workspace:ro" "$toolchain_image" \
            bash -c 'set -euo pipefail; cd /tmp; quint typecheck /workspace/formal/quint/sqlite_wal_csr_sync.qnt; quint test --main=sqlite_wal_csr_sync /workspace/formal/quint/sqlite_wal_csr_sync.qnt; quint verify --main=sqlite_wal_csr_sync --invariant=inv_all --max-steps=8 --verbosity=1 /workspace/formal/quint/sqlite_wal_csr_sync.qnt | grep -F "[ok] No violation found"'
    fi
    echo "SQLite hypergraph Z3 (5/5 UNSAT) & Quint WAL CSR sync verified."
}

run_stage_release_receipt_formal() {
    if (( has_local_quint )); then
        quint typecheck "$root/formal/quint/release_receipt_lifecycle.qnt"
        quint test --main=release_receipt_lifecycle "$root/formal/quint/release_receipt_lifecycle.qnt"
        quint verify --main=release_receipt_lifecycle --invariant=inv_all --max-steps=8 --verbosity=1 \
            "$root/formal/quint/release_receipt_lifecycle.qnt" | grep -F '[ok] No violation found'
    else
        docker run --rm --network none --label "$release_label" \
            -v "$root:/workspace:ro" "$toolchain_image" \
            bash -c 'set -euo pipefail; cd /tmp; quint typecheck /workspace/formal/quint/release_receipt_lifecycle.qnt; quint test --main=release_receipt_lifecycle /workspace/formal/quint/release_receipt_lifecycle.qnt; quint verify --main=release_receipt_lifecycle --invariant=inv_all --max-steps=8 --verbosity=1 /workspace/formal/quint/release_receipt_lifecycle.qnt | grep -F "[ok] No violation found"'
    fi
    echo "Quint release_receipt_lifecycle verified."
}

run_stage_rpc_protocol_formal() {
    if (( has_local_quint )); then
        quint typecheck "$root/formal/quint/stage_rpc_protocol.qnt"
        quint test --main=stage_rpc_protocol "$root/formal/quint/stage_rpc_protocol.qnt"
        quint verify --main=stage_rpc_protocol --invariant=inv_all --max-steps=8 --verbosity=1 \
            "$root/formal/quint/stage_rpc_protocol.qnt" | grep -F '[ok] No violation found'
    else
        docker run --rm --network none --label "$release_label" \
            -v "$root:/workspace:ro" "$toolchain_image" \
            bash -c 'set -euo pipefail; cd /tmp; quint typecheck /workspace/formal/quint/stage_rpc_protocol.qnt; quint test --main=stage_rpc_protocol /workspace/formal/quint/stage_rpc_protocol.qnt; quint verify --main=stage_rpc_protocol --invariant=inv_all --max-steps=8 --verbosity=1 /workspace/formal/quint/stage_rpc_protocol.qnt | grep -F "[ok] No violation found"'
    fi
    echo "Quint stage_rpc_protocol verified."
}

run_stage_policy_engine_formal() {
    if (( has_local_solvers )); then
        local out
        out="$(z3 -smt2 "$root/formal/smt/policy_engine_proofs.smt2")"
        test "$(printf '%s\n' "$out" | grep -c '^unsat$')" -eq 6 || { echo "FAIL: policy_engine_proofs.smt2: $out" >&2; exit 1; }
    else
        docker run --rm --network none --label "$release_label" \
            -v "$root:/workspace:ro" "$toolchain_image" \
            bash -c 'set -euo pipefail; out="$(z3 -smt2 /workspace/formal/smt/policy_engine_proofs.smt2)"; test "$(printf "%s\n" "$out" | grep -c "^unsat$")" -eq 6'
    fi
    echo "Policy Engine Z3 (6/6 UNSAT) proofs verified."
}

# Run the timed Alethe stage in an isolated, non-contended slot before the
# parallel solver fan-out so the 5.0s budget reflects true solver performance.
status=0
alethe_rc=0
run_stage_alethe >"$log_dir/alethe.log" 2>&1 || alethe_rc=$?
if (( alethe_rc != 0 )); then
    echo "=== FAILED formal stage: alethe (exit $alethe_rc) ===" >&2
    cat "$log_dir/alethe.log" >&2
    status=1
else
    cat "$log_dir/alethe.log"
fi

run_stage_adapter >"$log_dir/adapter.log" 2>&1 & pid_adapter=$!
run_stage_smt18 >"$log_dir/smt18.log" 2>&1 & pid_smt18=$!
run_stage_smt_systems_primitives >"$log_dir/smt_sysprim.log" 2>&1 & pid_smt_sysprim=$!
run_stage_smt_hypergraph_compiler >"$log_dir/smt_hypergraph.log" 2>&1 & pid_smt_hypergraph=$!
python3 -B formal/ir-val/validate_refinement.py >"$log_dir/alive2.log" 2>&1 & pid_alive2=$!
python3 -B formal/quint/verify_quint.py >"$log_dir/quint.log" 2>&1 & pid_quint=$!
run_stage_async_reactor >"$log_dir/async_reactor.log" 2>&1 & pid_async=$!
run_stage_sqlite_hypergraph_formal >"$log_dir/sqlite_formal.log" 2>&1 & pid_sqlite_formal=$!
run_stage_release_receipt_formal >"$log_dir/release_receipt.log" 2>&1 & pid_release_receipt=$!
run_stage_rpc_protocol_formal >"$log_dir/stage_rpc_protocol.log" 2>&1 & pid_stage_rpc=$!
run_stage_policy_engine_formal >"$log_dir/policy_engine.log" 2>&1 & pid_policy_engine=$!

stages=(adapter smt18 smt_sysprim smt_hypergraph alive2 quint async_reactor sqlite_formal release_receipt stage_rpc_protocol policy_engine)
pids=("$pid_adapter" "$pid_smt18" "$pid_smt_sysprim" "$pid_smt_hypergraph" "$pid_alive2" "$pid_quint" "$pid_async" "$pid_sqlite_formal" "$pid_release_receipt" "$pid_stage_rpc" "$pid_policy_engine")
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
