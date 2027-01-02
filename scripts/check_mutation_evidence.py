#!/usr/bin/env python3
"""Check the locked mutation policy before starting expensive release packaging."""

import argparse
import json
from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def mutation_policy():
    pack = tomllib.loads((ROOT / "policies/mutation-assurance.toml").read_text())
    rule, = [r for r in pack["policy"] if r["id"] == "MUT-001"]
    if not rule["locked"] or rule["mode"] != "enforce" or rule["params"]["expect"] != "empty":
        raise SystemExit("MUT-001 must be locked and enforcing")
    return rule["params"]["sql"]


def query(cli, db, sql):
    cmd = [cli, "graph", "query", "--json"]
    if db:
        cmd.extend(["--db", db])
    result = subprocess.run([*cmd, sql], cwd=ROOT, check=True, capture_output=True, text=True)
    data = json.loads(result.stdout)
    if not isinstance(data["rows"], list) or len(data["rows"]) != data["row_count"]:
        raise SystemExit("Invalid hypergraph query result")
    return data["rows"]


def check(cli, db=None):
    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]
    expected = {tomllib.loads((ROOT / path / "Cargo.toml").read_text())["package"]["name"]
                for path in workspace["members"]}
    inventory = query(cli, db, "SELECT crate_name FROM v_mutants")
    missing = expected - {name for name, in inventory}
    if not expected or missing:
        raise SystemExit(f"Incomplete mutation inventory, missing {sorted(missing)}")
    failures = query(cli, db, mutation_policy())
    if failures:
        details = ", ".join(f"{name} ({status}, {pct}%)" for name, status, pct, _ in failures)
        raise SystemExit(f"MUT-001 blocked packaging for {len(failures)} crate(s): {details}")
    print(f"MUT-001 passed for {len(expected)} workspace crates")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--db")
    args = parser.parse_args()
    binaries = [p for p in (ROOT / "target/debug/prpl", ROOT / "target/release/prpl") if p.is_file()]
    if not binaries:
        raise SystemExit("Build prpl before checking mutation evidence")
    check(max(binaries, key=lambda p: p.stat().st_mtime_ns), args.db)
