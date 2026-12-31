"""PRPL graph CLI facet and CSR parity benchmark fixture."""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time

BENCH_DIR = pathlib.Path(__file__).resolve().parent
REPO_ROOT = BENCH_DIR.parents[1]
DEFAULT_PRPL = REPO_ROOT / "target" / "release" / "prpl"


def run_cli(
    prpl_bin: pathlib.Path,
    cwd: pathlib.Path,
    env: dict[str, str],
    label: str,
    args: list[str],
) -> dict[str, object]:
    start = time.perf_counter_ns()
    proc = subprocess.run([str(prpl_bin), *args], cwd=cwd, env=env, capture_output=True, text=True, timeout=120)
    wall_ms = round((time.perf_counter_ns() - start) / 1e6, 3)
    try:
        parsed = json.loads(proc.stdout)
    except ValueError:
        parsed = proc.stdout.strip()
    if proc.returncode != 0:
        raise RuntimeError(f"{label} failed (rc={proc.returncode}): {proc.stderr.strip()}")
    return {"label": label, "wall_ms": wall_ms, "exit": proc.returncode, "result": parsed}


def run_graph_fixture(prpl_bin: pathlib.Path, work_dir: pathlib.Path, smoke: bool) -> dict[str, object]:
    project = work_dir / "graph-fixture"
    modules = project / "modules"
    modules.mkdir(parents=True, exist_ok=True)
    db = work_dir / "graph-fixture.sqlite"
    (project / "pkg.toml").write_text(
        '[package]\nname = "graph_fixture"\nversion = "0.1.0"\nlevel = 3\nlicense = "MIT"\n'
        '[capabilities]\nfs = "none"\nnet = false\nexec = false\nenv = false\nffi = false\ngpu = false\n',
        encoding="utf-8",
    )
    count = 16 if smoke else 128
    for i in range(count):
        (modules / f"f{i:03}.prpl").write_text(
            f"fn helper_{i}(x: int): int {{\n    return x + {i}\n}}\n"
            f"fn consumer_{i}(x: int): int {{\n    return helper_{i}(x) * 2\n}}\n",
            encoding="utf-8",
        )
    single = project / "single.prpl"
    base = "export fn helper(x: int): int {\n    return x + 1\n}\n"
    single.write_text(base, encoding="utf-8")
    env = dict(os.environ, TMPDIR=str(work_dir))

    def graph(label: str, sub: str, *extra: str) -> dict[str, object]:
        cmd = ["graph", sub, "--db", str(db), "--json"]
        if sub == "index":
            cmd.extend(["--include", "single.prpl", "--include", "modules"])
        cmd.extend(extra)
        return run_cli(prpl_bin, project, env, label, cmd)

    rows = [
        graph("cold_index", "index"),
        graph("cold_csr_parity", "verify-csr"),
        graph("unchanged_index", "index"),
    ]
    single.write_text("// comment only\n" + base, encoding="utf-8")
    rows.append(graph("comment_facet", "diff-facets", "file:single.prpl"))
    rows.append(graph("comment_index", "index"))
    single.write_text("// comment only\n" + base.replace("x + 1", "x + 2"), encoding="utf-8")
    rows.append(graph("body_facet", "diff-facets", "file:single.prpl"))
    rows.append(graph("body_index", "index"))
    rows.append(graph("body_csr_parity", "verify-csr"))
    return {"fixture_source_files": count + 1, "steps": rows}


def main() -> int:
    parser = argparse.ArgumentParser(description="Annex H actual PRPL graph CLI benchmark.")
    parser.add_argument("--smoke", action="store_true", help="Run fast smoke benchmark.")
    parser.add_argument("--prpl", type=pathlib.Path, default=DEFAULT_PRPL, help="Path to prpl binary.")
    args = parser.parse_args()

    prpl_bin = args.prpl.resolve()
    with tempfile.TemporaryDirectory(prefix="prpl_actual_graph_") as tmp:
        data = run_graph_fixture(prpl_bin, pathlib.Path(tmp), args.smoke)

    receipt = {
        "benchmark": "hypergraph_compiler_actual_graph",
        "mode": "smoke" if args.smoke else "full",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "compiler_sha256": hashlib.sha256(prpl_bin.read_bytes()).hexdigest(),
        **data,
    }
    sys.stdout.write(json.dumps(receipt, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
