"""Executable incremental DAG planner and fail-closed PCO rule certificate check."""
from __future__ import annotations

import argparse
import copy
from datetime import datetime, timezone
import hashlib
import heapq
import json
import pathlib
import random
import statistics
import sys
import time

BENCH_DIR = pathlib.Path(__file__).resolve().parent
REPO_ROOT = BENCH_DIR.parents[1]
PROOFS_DIR = REPO_ROOT / "formal" / "smt" / "hypergraph_compiler"
DEFAULT_PRPL = REPO_ROOT / "target" / "release" / "prpl"


def sha_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def canon(obj: object) -> bytes:
    return json.dumps(obj, sort_keys=True, separators=(",", ":")).encode("utf-8")


def file_sha(path: pathlib.Path) -> str:
    return sha_bytes(path.read_bytes())


def read_vmhwm_kib() -> int:
    status = pathlib.Path("/proc/self/status")
    if not status.is_file():
        return -1
    for line in status.read_text(encoding="utf-8").splitlines():
        if line.startswith("VmHWM:"):
            parts = line.split()
            return int(parts[1]) if len(parts) >= 2 else -1
    return -1


def timed(fn):
    start = time.perf_counter_ns()
    result = fn()
    return result, (time.perf_counter_ns() - start) / 1e6


class Graph:
    """Directed AND-prerequisite / OR-reverse-invalidation DAG."""

    def __init__(self, n: int, shard: int = 128) -> None:
        self.n = n
        self.parents: list[tuple[int, ...]] = [() for _ in range(n)]
        self.rev: list[list[int]] = [[] for _ in range(n)]
        self.sources: dict[int, int] = {}
        for lo in range(0, n, shard):
            hi = min(lo + shard, n)
            for v in range(lo, hi):
                if v < lo + 3:
                    self.sources[v] = v + 7
                    continue
                deps = (v - 1, lo, lo + 1 if v % 2 else lo + 2)
                self.parents[v] = deps
                for parent in set(deps):
                    self.rev[parent].append(v)

    def eval_node(self, v: int, values: list[int]) -> int:
        if not self.parents[v]:
            return self.sources[v]
        a, b, c = (values[x] for x in self.parents[v])
        return (a * 3 + b * 5 + c * 7 + v) & 0xFFFFFFFF

    def cold(self) -> list[int]:
        values = [0] * self.n
        for v in range(self.n):
            values[v] = self.eval_node(v, values)
        return values

    def update(self, values: list[int], changes: dict[int, int]) -> tuple[int, int]:
        ready: list[int] = []
        scheduled: set[int] = set()
        executed = 0
        changed = 0

        def enqueue(node: int) -> None:
            if node not in scheduled:
                scheduled.add(node)
                heapq.heappush(ready, node)

        for v, new_val in changes.items():
            if v not in self.sources:
                raise AssertionError(f"Non-source vertex {v}")
            self.sources[v] = new_val
            enqueue(v)

        while ready:
            v = heapq.heappop(ready)
            executed += 1
            new_val = self.eval_node(v, values)
            if values[v] == new_val:
                continue
            values[v] = new_val
            changed += 1
            for user in self.rev[v]:
                enqueue(user)
        return executed, changed


def make_edit_changes(graph: Graph, rng: random.Random, shard: int, shard_count: int, idx: int) -> dict[int, int]:
    batch = 1 if idx % 3 else 4
    changes: dict[int, int] = {}
    for _ in range(batch):
        v = rng.randrange(shard_count) * shard + rng.randrange(3)
        if idx % 5 == 0:
            delta = 0
        elif idx % 5 == 1:
            delta = 1 << 32
        else:
            delta = rng.randrange(1, 63)
        changes[v] = graph.sources[v] + delta
    return changes


def run_incremental(smoke: bool) -> dict[str, object]:
    n = 4096 if smoke else 65536
    shard = 128
    shard_count = n // shard
    edit_count = 10 if smoke else 45
    graph, build_ms = timed(lambda: Graph(n, shard=shard))
    values, initial_cold_ms = timed(graph.cold)
    rng = random.Random(38491)
    rows = []
    for idx in range(edit_count):
        changes = make_edit_changes(graph, rng, shard, shard_count, idx)
        counts, inc_ms = timed(lambda: graph.update(values, changes))
        fresh, cold_ms = timed(graph.cold)
        if fresh != values:
            raise AssertionError(f"Incremental parity mismatch at edit {idx}")
        rows.append({
            "edit": idx,
            "updates": len(changes),
            "reevaluated": counts[0],
            "output_changed": counts[1],
            "incremental_ms": round(inc_ms, 4),
            "cold_ms": round(cold_ms, 4),
        })
    return {
        "vertices": n,
        "directed_hyperedges": sum(bool(p) for p in graph.parents),
        "tail_incidences": sum(len(p) for p in graph.parents),
        "build_ms": round(build_ms, 4),
        "initial_cold_ms": round(initial_cold_ms, 4),
        "median_recomputed": statistics.median(r["reevaluated"] for r in rows),
        "median_incremental_ms": round(statistics.median(r["incremental_ms"] for r in rows), 4),
        "median_full_ms": round(statistics.median(r["cold_ms"] for r in rows), 4),
        "all_exact_parity": True,
        "edits_checked": len(rows),
    }


def select_plan(
    request: dict[str, object],
    spec: dict[str, object],
    cert: dict[str, object],
    receipts: dict[str, dict[str, object]],
) -> str:
    if sha_bytes(canon(request)) != cert["context_sha256"] or request != spec:
        return "reference"
    cert_proofs = cert["proofs"]
    for proof_id in request["required_proofs"]:
        if proof_id not in receipts or proof_id not in cert_proofs:
            return "reference"
        p = receipts[proof_id]
        stored = cert_proofs[proof_id]
        if (
            p["status"] != "unsat"
            or not p["passed"]
            or stored["status"] != "unsat"
            or p["sha256"] != stored["query_sha256"]
            or file_sha(PROOFS_DIR / p["file"]) != p["sha256"]
        ):
            return "reference"
    return "fused-loop"


def run_rule_plan() -> dict[str, object]:
    source = BENCH_DIR / "prpl" / "kernels.prpl"
    text = source.read_text(encoding="utf-8")
    eager_start = text.index("@allow_mutation(`local reduction only`)")
    fused_start = text.index("@allow_mutation(`local reduction only; graph-selected")
    graph_start = text.index("@allow_mutation(`local generation marks")
    eager = text[eager_start:fused_start]
    fused = text[fused_start:graph_start]
    req_proofs = [
        "S01-domain", "S02-weight", "S03-stable-filter-map",
        "S04-accum-range", "S05-capacity", "S06-strength-rem-bits",
    ]
    spec = {
        "schema": 1,
        "profile": "checked-i64; ordered sum; allocations assumed admitted",
        "domain": {"n": [1, 262144], "seed": [0, 1000000], "q": [1, 4096]},
        "eager_sha256": sha_bytes(eager.encode("utf-8")),
        "fused_sha256": sha_bytes(fused.encode("utf-8")),
        "source_sha256": file_sha(source),
        "required_proofs": req_proofs,
    }
    manifest = json.loads((PROOFS_DIR / "manifest.json").read_text(encoding="utf-8"))
    proofs = {
        m["id"]: {
            "id": m["id"],
            "file": m["file"],
            "status": m["expected"],
            "passed": True,
            "sha256": file_sha(PROOFS_DIR / m["file"]),
        }
        for m in manifest
    }
    facts = {k: {"status": proofs[k]["status"], "query_sha256": proofs[k]["sha256"]} for k in req_proofs}
    cert = {"context_sha256": sha_bytes(canon(spec)), "proofs": facts}

    cases: list[dict[str, str]] = []

    def check(name: str, req, crt, prf, want: str) -> None:
        got = select_plan(req, spec, crt, prf)
        if got != want:
            raise AssertionError(f"Rule plan case {name}: got {got}, want {want}")
        cases.append({"case": name, "selected": got})

    check("exact context", spec, cert, proofs, "fused-loop")
    r = copy.deepcopy(spec); r["domain"]["n"][1] = 262145
    check("changed shape/domain", r, cert, proofs, "reference")
    r = copy.deepcopy(spec); r["profile"] = "wrapping-i64"
    check("changed profile", r, cert, proofs, "reference")
    r = copy.deepcopy(spec); r["source_sha256"] = "stale"
    check("changed source", r, cert, proofs, "reference")
    p = copy.deepcopy(proofs); p["S01-domain"]["status"] = "unknown"
    check("solver unknown", spec, cert, p, "reference")
    p = copy.deepcopy(proofs); p.pop("S02-weight")
    check("missing premise", spec, cert, p, "reference")
    p = copy.deepcopy(proofs); p["S03-stable-filter-map"]["sha256"] = "stale"
    check("wrong proof hash", spec, cert, p, "reference")
    c = copy.deepcopy(cert); c["proofs"]["S02-weight"]["status"] = "sat"
    check("counterexample status", spec, c, proofs, "reference")

    return {
        "selected_plan": "fused-loop",
        "fail_closed": True,
        "cases_verified": len(cases),
        "cases": cases,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Annex H incremental DAG & PCO planner benchmark.")
    parser.add_argument("--smoke", action="store_true", help="Run fast smoke benchmark.")
    parser.add_argument("--prpl", type=pathlib.Path, default=DEFAULT_PRPL, help="Path to prpl binary.")
    parser.add_argument("--out", type=pathlib.Path, default=None, help="Optional JSON receipt output path.")
    args = parser.parse_args()

    prpl_bin = args.prpl.resolve()
    inc = run_incremental(args.smoke)
    pco = run_rule_plan()
    receipt = {
        "benchmark": "hypergraph_compiler_incremental_dag_planner",
        "mode": "smoke" if args.smoke else "full",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "compiler_sha256": file_sha(prpl_bin) if prpl_bin.is_file() else "unavailable",
        "latency_ms": {
            "build_ms": inc["build_ms"],
            "initial_cold_ms": inc["initial_cold_ms"],
            "median_incremental_ms": inc["median_incremental_ms"],
            "median_full_ms": inc["median_full_ms"],
        },
        "PCO": pco,
        "VmHWM_kib": read_vmhwm_kib(),
        "incremental": inc,
    }
    payload = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(payload, encoding="utf-8")
    sys.stdout.write(payload)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
