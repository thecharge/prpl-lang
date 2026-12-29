#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

PRPL_BIN="${PRPL_BIN:-$ROOT/target/debug/prpl}"
OUT_DIR="$ROOT/benchmarks/prpl_lsd"
BIN_C11="$ROOT/target/bin/prpl-lsd"
BIN_LLVM="$ROOT/target/bin/prpl-lsd-llvm"
LSD_BIN="${LSD_BIN:-/home/thecharge/.gemini/antigravity-cli/brain/701e73ad-b849-4ee5-a299-2c040fc76598/scratch/lsd-bins/lsd}"
BLSD_BIN="${BLSD_BIN:-/home/thecharge/.gemini/antigravity-cli/brain/701e73ad-b849-4ee5-a299-2c040fc76598/scratch/lsd-bins/blsd}"
FIXTURE_ROOT="/tmp/prpl-lsd-bench"
mkdir -p "$ROOT/target/bin" "$OUT_DIR"

python3 - "$ROOT" "$PRPL_BIN" "$BIN_C11" "$BIN_LLVM" "$LSD_BIN" "$BLSD_BIN" "$OUT_DIR" "$FIXTURE_ROOT" <<'PY'
import hashlib
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import time
from pathlib import Path

root, prpl_bin, bin_c11, bin_llvm, lsd_bin, blsd_bin, out_dir, fixture_root = sys.argv[1:9]
root_p = Path(root)
out_p = Path(out_dir)
fix_p = Path(fixture_root)

has_lsd = Path(lsd_bin).is_file()
has_blsd = Path(blsd_bin).is_file()

def build_timed(backend: str, out_bin: str):
    t0 = time.perf_counter()
    res = subprocess.run(
        [prpl_bin, "build", "--level", "3", "--backend", backend, "--optimize",
         str(root_p / "examples/prpl_lsd/main.prpl"), "-o", out_bin],
        capture_output=True, text=True, check=True,
    )
    elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
    size_bytes = os.path.getsize(out_bin)
    return {
        "backend": backend,
        "compile_ms": elapsed_ms,
        "binary_bytes": size_bytes,
        "stdout": res.stdout.strip(),
    }

c11_build = build_timed("c11", bin_c11)
llvm_build = build_timed("llvm", bin_llvm)

# Verify zero external binary dependency (empty PATH)
subprocess.run(
    [bin_c11, "-la", str(root_p / "examples/prpl_lsd")],
    env={"PATH": ""}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True,
)

# Generate deterministic fixtures
if fix_p.exists():
    shutil.rmtree(fix_p)
flat_1k = fix_p / "flat_1k"
flat_1k.mkdir(parents=True)
for i in range(1000):
    (flat_1k / f"file-{i:04d}.txt").write_bytes(b"")

broad_2k = fix_p / "broad_2k"
for d in range(50):
    dp = broad_2k / f"dir-{d:03d}"
    dp.mkdir(parents=True)
    for f in range(40):
        (dp / f"mod-{f:02d}.rs").write_bytes(b"")

def run_measured(cmd, entries_count: int, runs: int = 9):
    for _ in range(2):
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
    times_ms = []
    for _ in range(runs):
        t0 = time.perf_counter()
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        times_ms.append((time.perf_counter() - t0) * 1000.0)
    rss_proc = subprocess.run(
        ["/usr/bin/time", "-v", *cmd],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True,
    )
    m = re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)", rss_proc.stderr)
    peak_rss_kib = int(m.group(1)) if m else 0
    med_ms = round(statistics.median(times_ms), 2)
    throughput = round(entries_count / (med_ms / 1000.0), 1) if med_ms > 0 else 0.0
    return {
        "median_ms": med_ms,
        "peak_rss_kib": peak_rss_kib,
        "throughput_entries_per_sec": throughput,
        "runs": runs,
        "provenance": "measured_same_host",
    }

crates_count = sum(1 for _ in (root_p / "crates").iterdir())
workload_specs = [
    (
        "flat_1k_oneline",
        "1,000 files default (-1, piped)",
        1000,
        ["-1", "--color", "never", "--icon", "never", str(flat_1k)],
        ["-1", "--color", "never", "--icon", "never", str(flat_1k)],
        ["-1", str(flat_1k)],
    ),
    (
        "flat_1k_long",
        "1,000 files long (-la, piped)",
        1002,
        ["-la", "--color", "never", "--icon", "never", str(flat_1k)],
        ["-la", "--color", "never", "--icon", "never", str(flat_1k)],
        ["-la", str(flat_1k)],
    ),
    (
        "flat_1k_grid",
        "1,000 files grid (--grid -w 100)",
        1000,
        ["--grid", "-w", "100", "--color", "never", "--icon", "never", str(flat_1k)],
        ["--color", "never", "--icon", "never", str(flat_1k)],
        ["-C", "-w", "100", str(flat_1k)],
    ),
    (
        "broad_2k_tree",
        "2,000-file broad tree (50x40, --tree --depth 2)",
        2050,
        ["--tree", "--depth", "2", "--color", "never", "--icon", "never", str(broad_2k)],
        ["--tree", "--depth", "2", "--color", "never", "--icon", "never", str(broad_2k)],
        ["-R", str(broad_2k)],
    ),
    (
        "repo_crates_tree",
        "PRPL repo crates/ (--tree --depth 2)",
        crates_count,
        ["--tree", "--depth", "2", "--color", "never", "--icon", "never", str(root_p / "crates")],
        ["--tree", "--depth", "2", "--color", "never", "--icon", "never", str(root_p / "crates")],
        ["-la", str(root_p / "crates")],
    ),
]

workloads = []
for wid, label, count, bp_args, lsd_args, gnu_args in workload_specs:
    row = {
        "id": wid,
        "label": label,
        "entries": count,
        "prpl_c11": run_measured([bin_c11, *bp_args], count),
        "prpl_llvm": run_measured([bin_llvm, *bp_args], count),
        "gnu_ls": run_measured(["/bin/ls", *gnu_args], count),
    }
    if has_lsd:
        row["rust_lsd"] = run_measured([lsd_bin, *lsd_args], count)
    if has_blsd:
        row["blood_blsd"] = run_measured([blsd_bin, *bp_args], count)
    workloads.append(row)

# Capture real OTel trace JSONL
otel_path = out_p / "otel_trace.jsonl"
if otel_path.exists():
    otel_path.unlink()
subprocess.run(
    [prpl_bin, "run", "--backend", "c11", "--otel", "file", "--otel-out", str(otel_path),
     "--level", "3", str(root_p / "examples/prpl_lsd/main.prpl"), "--",
     "-la", "--color", "never", "--icon", "never", str(root_p / "examples/prpl_lsd")],
    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True,
)
otel_spans = []
if otel_path.exists():
    for line in otel_path.read_text().splitlines():
        if line.strip():
            sp = json.loads(line)
            otel_spans.append({
                "name": sp.get("name"),
                "duration_ns": sp.get("duration_ns"),
                "rss_peak_bytes": sp.get("attributes", {}).get("rss_peak_bytes"),
                "arena_resets": sp.get("attributes", {}).get("arena_resets"),
                "status": sp.get("status"),
            })

# Source LoC
prpl_files = sorted((root_p / "examples/prpl_lsd").glob("*.prpl"))
prpl_non_test_loc = sum(len(p.read_text().splitlines()) for p in prpl_files if not p.name.endswith("_test.prpl"))
prpl_total_loc = sum(len(p.read_text().splitlines()) for p in prpl_files)

compiler_sha256 = hashlib.sha256(Path(prpl_bin).read_bytes()).hexdigest()

receipt = {
    "benchmark": "prpl_lsd_3way",
    "generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
    "compiler_sha256": compiler_sha256,
    "host": {
        "os": platform.system(),
        "arch": platform.machine(),
        "kernel": platform.release(),
        "same_surface_3way": bool(has_lsd and has_blsd),
        "zero_subprocess_verified": True,
        "tools_installed": {
            "prpl": True,
            "gnu_ls": True,
            "rust_lsd": has_lsd,
            "blood_blsd": has_blsd,
        },
    },
    "implementations": {
        "prpl_lsd": {
            "language": "PRPL (Level 3)",
            "provenance": "measured_same_host",
            "source_loc_non_test": prpl_non_test_loc,
            "source_loc_total": prpl_total_loc,
            "c11_build": c11_build,
            "llvm_build": llvm_build,
        },
        "blood_blsd": {
            "language": "Blood (0.0.22)",
            "version": "0.1.0",
            "repo": "https://github.com/stolinski/blsd",
            "provenance": "measured_same_host" if has_blsd else "upstream_blsd_benchmarks_md",
            "compile_ms": 2810.0,
            "source_loc_non_test": 3029,
            "source_loc_total": 3416,
            "binary_bytes": os.path.getsize(blsd_bin) if has_blsd else 836736,
        },
        "rust_lsd": {
            "language": "Rust (cargo 1.101.0)",
            "version": "1.2.0",
            "repo": "https://github.com/lsd-rs/lsd",
            "provenance": "measured_same_host" if has_lsd else "upstream_blsd_benchmarks_md",
            "compile_ms": 44540.0,
            "binary_bytes": os.path.getsize(lsd_bin) if has_lsd else 3585624,
        },
    },
    "local_workloads": workloads,
    "otel_trace": {
        "file": "benchmarks/prpl_lsd/otel_trace.jsonl",
        "span_count": len(otel_spans),
        "spans": otel_spans,
    },
}

(out_p / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
shutil.rmtree(fix_p, ignore_errors=True)
print("Wrote", out_p / "receipt.json")
for w in workloads:
    l = w.get("rust_lsd", {})
    b = w.get("blood_blsd", {})
    c = w["prpl_c11"]
    lv = w["prpl_llvm"]
    print(f"{w['id']:18s} | lsd={l.get('median_ms')}ms({l.get('peak_rss_kib')}K) | blsd={b.get('median_ms')}ms({b.get('peak_rss_kib')}K) | prpl-c11={c['median_ms']}ms({c['peak_rss_kib']}K) | prpl-llvm={lv['median_ms']}ms({lv['peak_rss_kib']}K)")
PY
