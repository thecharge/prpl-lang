#!/usr/bin/env python3
"""Automated verifier for PRPL 100% Language Compliance Matrix (Task 10.7)."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MATRIX_PATH = ROOT / "docs" / "compliance" / "language-matrix.md"
DECISION_PATH = ROOT / "docs" / "guides" / "stdlib-decision-matrix.md"
DIAG_MANUAL_PATH = ROOT / "docs" / "manual" / "diagnostics.md"
GBNF_PATH = ROOT / "tests" / "grammar" / "prpl.gbnf"
STD_MODS_PATH = ROOT / "crates" / "prpl-stdlib" / "src" / "effect_modules.rs"
PARITY_TOML_PATH = ROOT / "tooling" / "standards" / "parity_matrix.toml"

REQUIRED_BACKENDS = (
    "vm-tree",
    "vm-slab",
    "c11-o0",
    "c11-o3",
    "llvm",
    "cranelift",
    "wasm",
    "embedded-rv32",
)


def parse_std_modules() -> dict[str, str]:
    """Return {module_path: target_profile} for every STD_MODULES entry."""
    text = STD_MODS_PATH.read_text(encoding="utf-8")
    match = re.search(
        r"pub const STD_MODULES:\s*&\[StdModuleSpec\]\s*=\s*&\[(.*?)\n\];",
        text,
        re.S,
    )
    if not match:
        raise RuntimeError("Could not locate STD_MODULES in effect_modules.rs")
    modules: dict[str, str] = {}
    for entry in match.group(1).split("StdModuleSpec {")[1:]:
        path_m = re.search(r'path:\s*"([^"]+)"', entry)
        tgt_m = re.search(r"targets:\s*TargetSupport::([A-Z_]+)", entry)
        if path_m and tgt_m:
            modules[path_m.group(1)] = tgt_m.group(1)
    return modules


def parse_cli_commands(prpl_bin: Path) -> list[str]:
    """Extract all subcommand names from `prpl --help`."""
    res = subprocess.run(
        [str(prpl_bin), "--help"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    cmds: list[str] = []
    for line in res.stdout.splitlines():
        match = re.match(r"^\s+prpl\s+([a-z][a-z0-9-]*)\b", line)
        if match and match.group(1) not in cmds:
            cmds.append(match.group(1))
    return cmds


def parse_diag_codes(prpl_bin: Path) -> list[str]:
    """Extract all diagnostic codes from `prpl diag --json`."""
    res = subprocess.run(
        [str(prpl_bin), "diag", "--json"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    )
    return [item["code"] for item in json.loads(res.stdout)]


def check_syntax_and_backends(matrix_text: str) -> tuple[bool, list[str], dict]:
    """Verify GBNF rules, 8 backends, and compliance levels."""
    errors: list[str] = []
    gbnf_text = GBNF_PATH.read_text(encoding="utf-8")
    gbnf_rules = set(re.findall(r"^([a-z][a-z0-9-]*)\s*::=", gbnf_text, re.M))
    parity_text = PARITY_TOML_PATH.read_text(encoding="utf-8")

    missing_backends = [
        b for b in REQUIRED_BACKENDS if b not in matrix_text or b not in parity_text
    ]
    if missing_backends:
        errors.append(f"Missing backends in matrix/parity_matrix.toml: {missing_backends}")

    cited_rules = re.findall(r"\|\s*`([a-z][a-z0-9-]*)`\s*\|\s*Y\s*\|", matrix_text)
    unknown_rules = [r for r in cited_rules if r not in gbnf_rules]
    if unknown_rules:
        errors.append(f"Matrix cites unknown GBNF rules: {unknown_rules}")

    for level in ("Level 1", "Level 2", "Level 3"):
        if level not in matrix_text:
            errors.append(f"Missing {level} specification in {MATRIX_PATH.name}")

    stats = {"backends": len(REQUIRED_BACKENDS), "syntax_forms": len(cited_rules)}
    return not errors, errors, stats


def check_cli_and_diags(prpl_bin: Path, matrix_text: str) -> tuple[bool, list[str], dict]:
    """Verify 100% of live CLI commands and diagnostic codes are documented."""
    errors: list[str] = []
    commands = parse_cli_commands(prpl_bin)
    missing_cmds = [c for c in commands if f"| `{c}` |" not in matrix_text]
    if missing_cmds:
        errors.append(f"Undocumented CLI commands in compliance matrix: {missing_cmds}")

    codes = parse_diag_codes(prpl_bin)
    diag_manual = DIAG_MANUAL_PATH.read_text(encoding="utf-8")
    missing_matrix = [c for c in codes if f"`{c}`" not in matrix_text]
    missing_manual = [c for c in codes if f"`{c}`" not in diag_manual]
    if missing_matrix:
        errors.append(f"Undocumented diagnostics in compliance matrix: {missing_matrix}")
    if missing_manual:
        errors.append(f"Undocumented diagnostics in docs/manual/diagnostics.md: {missing_manual}")

    stats = {"cli_commands": len(commands), "diagnostic_codes": len(codes)}
    return not errors, errors, stats


def check_stdlib_coverage(matrix_text: str) -> tuple[bool, list[str], dict]:
    """Verify all 66 std/* modules appear in compliance and decision matrices."""
    errors: list[str] = []
    modules = parse_std_modules()
    decision_text = DECISION_PATH.read_text(encoding="utf-8")
    missing_matrix = [m for m in sorted(modules) if f"`{m}`" not in matrix_text]
    missing_decision = [m for m in sorted(modules) if f"| `{m}` |" not in decision_text]
    if missing_matrix:
        errors.append(f"Missing std/* modules in compliance matrix: {missing_matrix}")
    if missing_decision:
        errors.append(f"Missing std/* modules in decision matrix: {missing_decision}")
    return not errors, errors, {"stdlib_modules": len(modules)}


def run_verification(prpl_bin: Path) -> dict:
    """Execute all compliance matrix checks and return structured receipt."""
    matrix_text = MATRIX_PATH.read_text(encoding="utf-8")
    checks = {
        "syntax_and_backends": check_syntax_and_backends(matrix_text),
        "cli_and_diagnostics": check_cli_and_diags(prpl_bin, matrix_text),
        "stdlib_modules": check_stdlib_coverage(matrix_text),
    }
    report: dict = {"passed": True, "prpl_bin": str(prpl_bin), "checks": {}}
    for name, (ok, errs, stats) in checks.items():
        report["checks"][name] = {"passed": ok, "errors": errs, "stats": stats}
        if not ok:
            report["passed"] = False
    return report


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Verify PRPL 100% Language Compliance Matrix.")
    parser.add_argument("--prpl-bin", default="target/release/prpl", help="Path to prpl binary.")
    parser.add_argument("--json-out", default="", help="Optional JSON receipt output path.")
    args = parser.parse_args(argv)

    prpl_bin = Path(args.prpl_bin)
    if not prpl_bin.is_absolute():
        prpl_bin = ROOT / prpl_bin
    if not prpl_bin.is_file():
        print(f"ERROR: prpl binary not found: {prpl_bin}", file=sys.stderr)
        return 2

    report = run_verification(prpl_bin)
    if args.json_out:
        out_path = Path(args.json_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    for name, data in report["checks"].items():
        status = "PASS" if data["passed"] else "FAIL"
        print(f"[{status}] {name}: {data['stats']}")
        for err in data["errors"]:
            print(f"  - {err}", file=sys.stderr)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
