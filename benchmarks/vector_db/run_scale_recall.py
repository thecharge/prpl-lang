"""Fixed-seed Vector DB scale recall@10 vs latency vs peak RSS benchmark (Task 8.8)."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests" / "hooks"))
from prpl_assets import asset_text

RECEIPT_PATH = ROOT / "benchmarks" / "vector_db" / "scale_recall_receipt.json"
DIM = 32
QUERIES = 10
K = 10


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv[1]).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


def lcg_code(seed, dim):
    s = seed
    out = []
    for _ in range(dim):
        s = (s * 1103515245 + 12345) & 2147483647
        out.append((s % 255) - 127)
    return out


def oracle_topk(n):
    codes = [lcg_code(42 + i * 7919, DIM) for i in range(n)]
    truth = []
    for q in range(QUERIES):
        qv = lcg_code(99991 + q * 104729, DIM)
        scored = [(-sum(a * b for a, b in zip(row, qv, strict=True)), idx) for idx, row in enumerate(codes)]
        scored.sort()
        truth.append([idx for _, idx in scored[:K]])
    return truth


def run_with_wait4(cmd, cwd):
    t0 = time.perf_counter()
    proc = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    _, status, rusage = os.wait4(proc.pid, 0)
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    stdout = proc.stdout.read()
    stderr = proc.stderr.read()
    proc.stdout.close()
    proc.stderr.close()
    rc = os.waitstatus_to_exitcode(status)
    return rc, stdout, stderr, elapsed_ms, rusage.ru_maxrss * 1024


def measure_scale(cli, n):
    tmpl = asset_text("benchmarks/vector_db/scale_recall.prpl")
    src = (
        tmpl.replace("__N__", str(n))
        .replace("__DIM__", str(DIM))
        .replace("__Q__", str(QUERIES))
        .replace("__K__", str(K))
    )
    truth = oracle_topk(n)
    with tempfile.TemporaryDirectory() as work:
        work_p = Path(work)
        prog = work_p / "bench.prpl"
        binary = work_p / "bench_bin"
        prog.write_text(src, encoding="utf-8")
        subprocess.run([str(cli), "build", "--level", "2", str(prog), "-o", str(binary)], check=True, capture_output=True)

        latencies = []
        peak_rss = 0
        got_lines = []
        for _ in range(3):
            rc, out, err, elapsed_ms, rss = run_with_wait4([str(binary)], work)
            if rc != 0:
                raise RuntimeError(f"bench failed (n={n}): {err}")
            latencies.append(elapsed_ms / QUERIES)
            peak_rss = max(peak_rss, rss)
            got_lines = out.strip().splitlines()

    recalls = []
    for got_line, want in zip(got_lines, truth, strict=True):
        got = [int(x) for x in got_line.split(",")]
        recalls.append(len(set(got) & set(want)) / K)

    latencies.sort()
    index_bytes = n * DIM
    return {
        "n_vectors": n,
        "dim": DIM,
        "queries": QUERIES,
        "k": K,
        "recall_at_10": round(sum(recalls) / len(recalls), 6),
        "p50_query_ms": round(latencies[len(latencies) // 2], 3),
        "p95_query_ms": round(latencies[-1], 3),
        "index_sq8_bytes": index_bytes,
        "peak_rss_bytes": peak_rss,
        "runtime_overhead_rss_bytes": max(0, peak_rss - index_bytes),
    }


def main():
    cli = resolve_cli()
    scales = [measure_scale(cli, n) for n in (1000, 10000, 100000)]
    receipt = {
        "seed": 42,
        "backend": "c11-native",
        "scales": scales,
    }
    RECEIPT_PATH.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
