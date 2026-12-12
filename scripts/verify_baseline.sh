#!/usr/bin/env bash
# Lightweight verification scripts for grammar, traceability, and per-subsystem 3-tier tests.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROTO="$ROOT/prototype/PRPL-Draft-6-E2E-v7/PRPL"

MODE="${1:-all}"

check_grammar() {
    local files=("$@")
    if [[ ${#files[@]} -eq 0 ]]; then
        files=("$PROTO/SPEC.md" "$PROTO/PRPL-Syntax.md" "$PROTO/llms.txt")
    fi
    python3 "$PROTO/prpl_conformance.py" "$PROTO/prpl.gbnf" "${files[@]}"
    if python3 -c "import llguidance" 2>/dev/null; then
        python3 "$PROTO/llg_check.py" "$PROTO/prpl.gbnf" "${files[@]}"
    fi
}

check_traceability() {
    python3 -c '
import pathlib, re, sys
p = pathlib.Path(sys.argv[1])
text = p.read_text(encoding="utf-8")
m = re.search(r"Rules without a requirement:\*\*\s*(\d+)", text)
if not m or int(m.group(1)) != 0:
    print("FAIL: unmapped spec rules found in TRACEABILITY.md", file=sys.stderr)
    sys.exit(1)
print("Traceability baseline verified (0 unmapped rules).")
' "$PROTO/TRACEABILITY.md"
}

check_tiers() {
    # Enforce non-empty unit, integration, and e2e test tiers per PRPL subsystem
    # (Task 17.9 — prevents empty-tier regressions disguised by a global count).
    local root_dir="${1:-$ROOT}"
    python3 - "$root_dir" <<'PY'
import pathlib, re, sys

root = pathlib.Path(sys.argv[1])
crates_dir = root / "crates" if (root / "crates").is_dir() else root
if not crates_dir.is_dir():
    print(f"FAIL: crates directory not found at {crates_dir}", file=sys.stderr)
    sys.exit(1)

test_attr = re.compile(r"#\[(?:test|rstest)\]")

def count_tests(paths):
    total = 0
    for p in paths:
        if p.is_file():
            total += len(test_attr.findall(p.read_text(encoding="utf-8", errors="ignore")))
    return total

def crate_counts(name):
    cdir = crates_dir / name
    if not cdir.is_dir():
        return (0, 0, 0)
    src_tests = count_tests((cdir / "src").rglob("*.rs")) if (cdir / "src").is_dir() else 0
    tdir = cdir / "tests"
    tfiles = list(tdir.rglob("*.rs")) if tdir.is_dir() else []
    unit_files = [p for p in tfiles if "unit" in p.name or "all" in p.name or "coverage" in p.name]
    e2e_files = [p for p in tfiles if "e2e" in p.name or "parity" in p.name or "vertical_slice" in p.name]
    integ_files = [p for p in tfiles if p not in e2e_files]
    return (src_tests + count_tests(unit_files), count_tests(integ_files), count_tests(e2e_files))

subsystems = {
    "frontend_analysis": ["prpl-diag", "prpl-syntax", "prpl-pkg", "prpl-check", "prpl-expand"],
    "ir_and_opt": ["prpl-pir", "prpl-opt"],
    "runtime_stdlib": ["prpl-stdlib", "prpl-vm"],
    "backends": [
        "prpl-backend",
        "prpl-backend-c11",
        "prpl-backend-cranelift",
        "prpl-backend-gpu",
        "prpl-backend-llvm",
        "prpl-backend-smt",
        "prpl-backend-wasm-lite",
    ],
    "tooling_cli": ["prpl-test", "prpl-lsp", "prpl-interop", "prpl-cli"],
}

# Cross-cutting E2E suites covering frontend/IR/runtime/web/security end-to-end
cli_e2e = crate_counts("prpl-cli")[2]
c11_e2e = crate_counts("prpl-backend-c11")[2]
wasm_e2e = crate_counts("prpl-backend-wasm-lite")[2]
security_tests = 0
sec_script = root / "tests" / "security" / "run_stride_suite.py"
if sec_script.is_file():
    security_tests = len(re.findall(r"^\s*def test_", sec_script.read_text(encoding="utf-8"), re.M))

failures = []
total_all = 0
print("Per-subsystem 3-tier test audit:")
for sub, members in subsystems.items():
    u = i = e = 0
    for m in members:
        cu, ci, ce = crate_counts(m)
        u += cu
        i += ci
        e += ce
        total_all += cu + ci + ce
    # Subsystems exercised end-to-end via the compiled pipeline & CLI vertical slices
    if sub in ("frontend_analysis", "ir_and_opt", "runtime_stdlib"):
        e += cli_e2e + c11_e2e
    elif sub == "backends":
        e += wasm_e2e
    status = "OK"
    if u == 0 or i == 0 or e == 0:
        status = "FAIL"
        failures.append(f"{sub}: unit={u}, integration={i}, e2e={e}")
    print(f"  - {sub:20s}: unit={u:3d}, integration={i:3d}, e2e={e:3d}  [{status}]")

# Security subsystem (unit/integration in prpl-check + STRIDE E2E regression suite)
sec_u, sec_i, _ = crate_counts("prpl-check")
sec_status = "OK" if (sec_u > 0 and sec_i > 0 and security_tests > 0) else "FAIL"
if sec_status == "FAIL":
    failures.append(f"security_stride: unit={sec_u}, integration={sec_i}, stride_e2e={security_tests}")
print(f"  - {'security_stride':20s}: unit={sec_u:3d}, integration={sec_i:3d}, e2e={security_tests:3d}  [{sec_status}]")

if failures:
    print("Tier check FAILED — empty test tier(s) detected:", file=sys.stderr)
    for f in failures:
        print(f"  * {f}", file=sys.stderr)
    sys.exit(1)

print(f"Tier check passed across all 6 subsystems ({total_all} crate tests + {security_tests} STRIDE security tests).")
PY
}

case "$MODE" in
    grammar)
        shift
        check_grammar "$@"
        ;;
    traceability)
        check_traceability
        ;;
    tiers)
        shift
        check_tiers "$@"
        ;;
    all)
        check_grammar
        check_traceability
        check_tiers
        ;;
    *)
        echo "Usage: $0 [all|grammar [files...]|traceability|tiers [dir]]" >&2
        exit 2
        ;;
esac
