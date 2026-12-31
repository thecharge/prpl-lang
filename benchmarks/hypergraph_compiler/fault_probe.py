"""Checked-arithmetic optimization fault-preservation probe for Annex H."""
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

BENCH_DIR = pathlib.Path(__file__).resolve().parent
REPO_ROOT = BENCH_DIR.parents[1]
DEFAULT_PRPL = REPO_ROOT / "target" / "release" / "prpl"


def run_cmd(label: str, cmd: list[str], cwd: pathlib.Path, env: dict[str, str]) -> dict[str, object]:
    proc = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=60)
    return {
        "label": label,
        "exit": proc.returncode,
        "stdout": proc.stdout.strip(),
        "stderr": proc.stderr.strip(),
    }


def probe_modes(prpl_bin: pathlib.Path, build_dir: pathlib.Path, smoke: bool) -> list[dict[str, object]]:
    probe_dir = BENCH_DIR / "probe"
    env = dict(os.environ, TMPDIR=str(build_dir))
    rows = [run_cmd("check", [str(prpl_bin), "check", "--json", "faults.prpl"], probe_dir, env)]
    cases = [("double_neg", "-9223372036854775807 - 1"), ("self_sub", "9223372036854775807")]
    flag_sets = [["--vm"], ["--backend", "c11", "--optimize"]] if smoke else [
        ["--vm"], ["--backend", "c11"], ["--backend", "c11", "--optimize"],
    ]
    base_src = (probe_dir / "faults.prpl").read_text(encoding="utf-8")
    pkg_toml = (probe_dir / "pkg.toml").read_text(encoding="utf-8")
    for fn, expr in cases:
        proj = build_dir / f"probe-{fn}"
        proj.mkdir(parents=True, exist_ok=True)
        (proj / "pkg.toml").write_text(pkg_toml, encoding="utf-8")
        main_file = proj / "main.prpl"
        main_file.write_text(base_src + f"\nfn main() {{\n    print({fn}({expr}))\n}}\n", encoding="utf-8")
        for flags in flag_sets:
            label = f"{fn}-{'-'.join(flags)}"
            rows.append(run_cmd(label, [str(prpl_bin), "run", *flags, str(main_file)], proj, env))
    return rows


def main() -> int:
    parser = argparse.ArgumentParser(description="Annex H fault-preservation probe.")
    parser.add_argument("--smoke", action="store_true", help="Run fast smoke probe.")
    parser.add_argument("--prpl", type=pathlib.Path, default=DEFAULT_PRPL, help="Path to prpl binary.")
    args = parser.parse_args()

    prpl_bin = args.prpl.resolve()
    with tempfile.TemporaryDirectory(prefix="prpl_fault_probe_") as tmp:
        rows = probe_modes(prpl_bin, pathlib.Path(tmp), args.smoke)

    receipt = {
        "benchmark": "hypergraph_compiler_fault_probe",
        "mode": "smoke" if args.smoke else "full",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "compiler_sha256": hashlib.sha256(prpl_bin.read_bytes()).hexdigest(),
        "probes": rows,
    }
    sys.stdout.write(json.dumps(receipt, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
