#!/usr/bin/env bash
# Task 10.1 verification gate: compiles PRPL conformance cases via `prpl build --target`
# to `wasm32-wasip2` and `wasm32-unknown-unknown`, verifying 100% parity on real
# `wasmtime 29.0.1` and real Chromium Playwright (`WebAssembly.instantiate`).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PRPL_BIN="${PRPL_BIN:-$ROOT_DIR/target/debug/prpl}"
if [[ ! -x "$PRPL_BIN" ]]; then
  cargo build -q -p prpl-cli
fi

TMP_DIR="$(mktemp -d)"
chmod 0755 "$TMP_DIR"
trap 'rm -rf "$TMP_DIR"' EXIT

CASES=(
  "tests/wasm/bas_arith.prpl"
  "tests/wasm/bas_strings.prpl"
  "tests/language/conformance/cases/ctl_defer.prpl"
  "tests/language/conformance/cases/con_cap_cancel.prpl"
  "tests/language/conformance/cases/con_sum_determinism.prpl"
  "tests/language/conformance/cases/mem_limit.prpl"
  "tests/language/conformance/cases/mem_limit_nested.prpl"
  "tests/language/conformance/cases/mem_result_moves.prpl"
  "tests/language/conformance/cases/mem_yield_moves.prpl"
  "tests/language/conformance/cases/queue_ring.prpl"
  "tests/wasm/board_cap.prpl"
  "tests/wasm/fn_closures.prpl"
  "tests/wasm/nested_validation.prpl"
  "tests/wasm/reduction_fault.prpl"
)

python3 - "$ROOT_DIR" "$PRPL_BIN" "$TMP_DIR" "${CASES[@]}" <<'PY'
import os
import json, subprocess, sys
from pathlib import Path

root = Path(sys.argv[1])
prpl_bin = sys.argv[2]
tmp = Path(sys.argv[3])
cases = sys.argv[4:]

if len(cases) != 14 or len(set(cases)) != 14:
    raise SystemExit("Expected 14 distinct WASM fixtures")
for case in cases:
    if not (root / case).is_file():
        raise SystemExit(f"Missing WASM fixture: {case}")

toolchain_image = subprocess.check_output([root / "docker/toolchain-image"], text=True).strip()
manifest = []
wasi_passed = 0

for idx, rel in enumerate(cases):
    src = root / rel
    name = src.stem
    level = "2"
    for line in src.read_text(encoding="utf-8").splitlines():
        if line.strip().startswith("// level:"):
            level = line.split(":", 1)[1].strip()
            break

    vm = subprocess.run(
        [prpl_bin, "run", "--vm", "--level", level, str(src)],
        capture_output=True, text=True, check=False
    )

    if rel.startswith("tests/wasm/"):
        lines = src.read_text().splitlines()
        expected = [line.removeprefix("// expect: ") for line in lines if line.startswith("// expect: ")]
        faults = [line.removeprefix("// fault: ") for line in lines if line.startswith("// fault: ")]
        assert (expected or faults) and len(faults) <= 1, rel
        assert vm.returncode == (2 if faults else 0), (rel, vm)
        assert vm.stdout.splitlines() == expected and vm.stderr.splitlines() == faults, (rel, vm)
    wasi_out = tmp / f"{idx}_{name}.wasi.wasm"
    subprocess.run(
        [prpl_bin, "build", "--level", level, str(src), "--target", "wasm32-wasip2", "-o", str(wasi_out)],
        check=True, capture_output=True, text=True
    )
    wt = subprocess.run(
        ["docker", "run", "--rm", "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"), "-v", f"{tmp}:{tmp}:ro", toolchain_image, "wasmtime", str(wasi_out)],
        capture_output=True, text=True, check=False
    )
    assert wt.returncode == vm.returncode, (
        f"wasmtime exit mismatch on {rel}: wasmtime={wt.returncode} vm={vm.returncode} err={wt.stderr}"
    )
    assert wt.stdout == vm.stdout, (
        f"wasmtime stdout mismatch on {rel}:\n  wasmtime={wt.stdout!r}\n  vm={vm.stdout!r}"
    )
    assert wt.stderr == vm.stderr, (
        f"wasmtime stderr mismatch on {rel}:\n  wasmtime={wt.stderr!r}\n  vm={vm.stderr!r}"
    )
    wasi_passed += 1

    br_out = tmp / f"{idx}_{name}.browser.wasm"
    subprocess.run(
        [prpl_bin, "build", "--level", level, str(src), "--target", "wasm32-unknown-unknown", "-o", str(br_out)],
        check=True, capture_output=True, text=True
    )
    manifest.append({
        "name": name,
        "wasm": str(br_out),
        "expected_exit": vm.returncode,
        "expected_stdout": vm.stdout,
        "expected_stderr": vm.stderr,
    })

manifest_path = tmp / "browser_manifest.json"
manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
print(f"Wasmtime 29.0.1 verified {wasi_passed}/{len(manifest)} LLVM wasm32-wasip2 binaries (100% VM parity).")
PY

node scripts/verify_wasm_browser.mjs "$TMP_DIR/browser_manifest.json"
echo "Task 10.1 WebAssembly (wasmtime + Chromium Playwright) gate passed."
