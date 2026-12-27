#!/usr/bin/env bash
# Task 10.1 verification gate: compiles PRPL conformance cases via `prpl build --target`
# to WASI Preview 1, Preview 2 and browser WebAssembly. Verify exact output
# and each ABI’s exit status in Wasmtime and Chromium Playwright.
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
import json
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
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
runtime = subprocess.check_output([
    "docker", "run", "--rm", "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"),
    toolchain_image, "wasmtime", "--version",
], text=True).strip()
# Stable wasi:cli/exit@0.2.3 accepts result, while Preview 1 preserves the code.
# https://github.com/WebAssembly/wasi-cli/blob/v0.2.3/wit/exit.wit
def verify_wasi(src, level, target, out, header, vm, expected_status):
    subprocess.run(
        [prpl_bin, "build", "--level", level, str(src), "--target", target, "-o", str(out)],
        check=True, stdout=subprocess.DEVNULL,
    )
    with out.open("rb") as f:
        if f.read(8) != header:
            raise ValueError(f"{src}: wrong WebAssembly encoding for {target}")
    execution = subprocess.run(
        ["docker", "run", "--rm", "--label", "io.prpl.release=" + os.environ.get("PRPL_RELEASE_ID", "standalone"),
         "-v", f"{tmp}:{tmp}:ro", toolchain_image, "wasmtime", str(out)],
        capture_output=True, check=False,
    )
    for field, expected in (("returncode", expected_status), ("stdout", vm.stdout), ("stderr", vm.stderr)):
        actual = getattr(execution, field)
        if actual != expected:
            raise ValueError(f"{src} {target} {field}: expected {expected!r}, got {actual!r}, stderr={execution.stderr!r}")


def verify_case(case):
    idx, rel = case
    src = root / rel
    name = src.stem
    level = "2"
    for line in src.read_text(encoding="utf-8").splitlines():
        if line.strip().startswith("// level:"):
            level = line.split(":", 1)[1].strip()
            break

    vm = subprocess.run(
        [prpl_bin, "run", "--vm", "--level", level, str(src)],
        capture_output=True, check=False
    )

    if rel.startswith("tests/wasm/"):
        lines = src.read_text().splitlines()
        expected = [line.removeprefix("// expect: ") for line in lines if line.startswith("// expect: ")]
        faults = [line.removeprefix("// fault: ") for line in lines if line.startswith("// fault: ")]
        if not (expected or faults) or len(faults) > 1:
            raise ValueError(f"Missing or ambiguous expectations for {rel}")
        if (vm.returncode != (2 if faults else 0) or vm.stdout.decode().splitlines() != expected
                or vm.stderr.decode().splitlines() != faults):
            raise ValueError(f"{rel}: VM oracle mismatch: {vm!r}")
    if vm.returncode not in (0, 2):
        raise ValueError(f"{rel}: unexpected VM status: {vm!r}")
    verify_wasi(src, level, "wasm32-wasip1", tmp / f"{idx}_{name}.p1.wasm",
                b"\x00asm\x01\x00\x00\x00", vm, vm.returncode)
    verify_wasi(src, level, "wasm32-wasip2", tmp / f"{idx}_{name}.p2.wasm",
                b"\x00asm\x0d\x00\x01\x00", vm, 0 if vm.returncode == 0 else 1)

    br_out = tmp / f"{idx}_{name}.browser.wasm"
    subprocess.run(
        [prpl_bin, "build", "--level", level, str(src), "--target", "wasm32-unknown-unknown", "-o", str(br_out)],
        check=True, capture_output=True, text=True
    )
    return {
        "name": name,
        "wasm": str(br_out),
        "expected_exit": vm.returncode,
        "expected_stdout": vm.stdout.decode(),
        "expected_stderr": vm.stderr.decode(),
    }

# Keep one VM oracle per fixture and bound concurrent builds like the Rust case pool.
workers = min(4, os.cpu_count() or 1, int(os.environ.get("NEXTEST_TEST_THREADS", "4")))
with ThreadPoolExecutor(max_workers=workers) as pool:
    manifest = list(pool.map(verify_case, enumerate(cases)))
manifest_path = tmp / "browser_manifest.json"
manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
print(f"{runtime} verified {len(manifest)}/{len(cases)} each of wasm32-wasip1 and wasm32-wasip2 "
      "(byte-exact VM streams, numeric Preview 1 exits and Preview 2 success/failure).")
PY

node scripts/verify_wasm_browser.mjs "$TMP_DIR/browser_manifest.json"
echo "Task 10.1 WebAssembly (wasmtime + Chromium Playwright) gate passed."
