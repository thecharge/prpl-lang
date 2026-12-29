#!/usr/bin/env bash
# Task 10.1 verification gate: compiles PRPL conformance cases via `prpl build --target`
# to WASI Preview 1, Preview 2 and browser WebAssembly. Verify exact output
# and each ABI’s exit status in Wasmtime (single batched container) and Chromium Playwright.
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
import base64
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


def build_wasi(src: Path, level: str, target: str, out: Path, header: bytes) -> None:
    subprocess.run(
        [prpl_bin, "build", "--level", level, str(src), "--target", target, "-o", str(out)],
        check=True, stdout=subprocess.DEVNULL,
    )
    with out.open("rb") as f:
        if f.read(8) != header:
            raise ValueError(f"{src}: wrong WebAssembly encoding for {target}")


def prepare_case(case: tuple[int, str]) -> dict:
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
        capture_output=True, check=False,
    )

    if rel.startswith("tests/wasm/"):
        lines = src.read_text(encoding="utf-8").splitlines()
        expected = [line.removeprefix("// expect: ") for line in lines if line.startswith("// expect: ")]
        faults = [line.removeprefix("// fault: ") for line in lines if line.startswith("// fault: ")]
        if not (expected or faults) or len(faults) > 1:
            raise ValueError(f"Missing or ambiguous expectations for {rel}")
        if (vm.returncode != (2 if faults else 0) or vm.stdout.decode().splitlines() != expected
                or vm.stderr.decode().splitlines() != faults):
            raise ValueError(f"{rel}: VM oracle mismatch: {vm!r}")
    if vm.returncode not in (0, 2):
        raise ValueError(f"{rel}: unexpected VM status: {vm!r}")

    p1_out = tmp / f"{idx}_{name}.p1.wasm"
    p2_out = tmp / f"{idx}_{name}.p2.wasm"
    br_out = tmp / f"{idx}_{name}.browser.wasm"
    build_wasi(src, level, "wasm32-wasip1", p1_out, b"\x00asm\x01\x00\x00\x00")
    build_wasi(src, level, "wasm32-wasip2", p2_out, b"\x00asm\x0d\x00\x01\x00")
    subprocess.run(
        [prpl_bin, "build", "--level", level, str(src), "--target", "wasm32-unknown-unknown", "-o", str(br_out)],
        check=True, capture_output=True, text=True,
    )

    stdout_b64 = base64.b64encode(vm.stdout).decode("ascii")
    stderr_b64 = base64.b64encode(vm.stderr).decode("ascii")
    # Stable wasi:cli/exit@0.2.3 accepts result, while Preview 1 preserves the code.
    return {
        "browser": {
            "name": name,
            "wasm": str(br_out),
            "expected_exit": vm.returncode,
            "expected_stdout": vm.stdout.decode(),
            "expected_stderr": vm.stderr.decode(),
        },
        "wasi_jobs": [
            {
                "src": rel,
                "target": "wasm32-wasip1",
                "wasm": str(p1_out),
                "expected_exit": vm.returncode,
                "expected_stdout_b64": stdout_b64,
                "expected_stderr_b64": stderr_b64,
            },
            {
                "src": rel,
                "target": "wasm32-wasip2",
                "wasm": str(p2_out),
                "expected_exit": 0 if vm.returncode == 0 else 1,
                "expected_stdout_b64": stdout_b64,
                "expected_stderr_b64": stderr_b64,
            },
        ],
    }


workers = min(8, os.cpu_count() or 1)
with ThreadPoolExecutor(max_workers=workers) as pool:
    prepared = list(pool.map(prepare_case, enumerate(cases)))

browser_manifest = [item["browser"] for item in prepared]
wasi_jobs = [job for item in prepared for job in item["wasi_jobs"]]
(tmp / "browser_manifest.json").write_text(json.dumps(browser_manifest), encoding="utf-8")
(tmp / "wasi_jobs.json").write_text(json.dumps(wasi_jobs), encoding="utf-8")
PY

toolchain_image="$(docker/toolchain-image)"
release_label="io.prpl.release=${PRPL_RELEASE_ID:-standalone}"

# Execute all 28 WASI checks inside 1 single Docker container concurrently with Playwright browser checks.
cat > "$TMP_DIR/run_wasi.py" <<'PY'
import base64
import json
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

jobs = json.loads(open(sys.argv[1], encoding="utf-8").read())
runtime = subprocess.check_output(["wasmtime", "--version"], text=True).strip()
assert len(jobs) == 28, f"Expected 28 WASI jobs, got {len(jobs)}"


def run_job(job: dict) -> str | None:
    proc = subprocess.run(["wasmtime", job["wasm"]], capture_output=True, check=False)
    exp_out = base64.b64decode(job["expected_stdout_b64"])
    exp_err = base64.b64decode(job["expected_stderr_b64"])
    for field, expected, actual in (
        ("returncode", job["expected_exit"], proc.returncode),
        ("stdout", exp_out, proc.stdout),
        ("stderr", exp_err, proc.stderr),
    ):
        if actual != expected:
            return (
                f"{job['src']} {job['target']} {field}: "
                f"expected {expected!r}, got {actual!r}, stderr={proc.stderr!r}"
            )
    return None


workers = min(8, os.cpu_count() or 1, len(jobs))
with ThreadPoolExecutor(max_workers=workers) as pool:
    errors = [err for err in pool.map(run_job, jobs) if err is not None]

if errors:
    for err in errors:
        print(f"FAIL: {err}", file=sys.stderr)
    sys.exit(1)

cases_count = len(jobs) // 2
print(
    f"{runtime} verified {cases_count}/{cases_count} each of wasm32-wasip1 and wasm32-wasip2 "
    "(byte-exact VM streams, numeric Preview 1 exits and Preview 2 success/failure)."
)
PY

docker run --rm --network none --label "$release_label" \
  -v "$TMP_DIR:$TMP_DIR:ro" "$toolchain_image" \
  python3 "$TMP_DIR/run_wasi.py" "$TMP_DIR/wasi_jobs.json" &
pid_wasi=$!

node scripts/verify_wasm_browser.mjs "$TMP_DIR/browser_manifest.json" &
pid_browser=$!

wasm_status=0
wait "$pid_wasi" || wasm_status=1
wait "$pid_browser" || wasm_status=1
if (( wasm_status != 0 )); then
  exit "$wasm_status"
fi

echo "Task 10.1 WebAssembly (wasmtime + Chromium Playwright) gate passed."
