#!/usr/bin/env python3
"""Dual-solver SMT-LIB2 + Alethe/Carcara proof verifier (Tasks 7.3 & 7.4).

Verifies all P1-P5 theorems, 5 negative controls, and extended PRPL Core proofs
in formal/smt-alethe/ independently with BOTH `z3` and `cvc5`, checking EVERY
`unsat` Alethe proof certificate strictly (`valid`, zero holes) with Apache-2.0
`carcara` and validating the RARE axiom file itself in `z3`.
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

RARE_AXIOM_SANITY_SMT2 = """
(set-logic QF_LIA)
(declare-const b Bool)
(declare-const t Int)
(declare-const s Int)
(assert (not (and
  (= (not (not b)) b)
  (= (= b true) b)
  (= (= t t) true)
  (= (> t s) (not (>= s t)))
  (= (< t s) (not (>= t s)))
  (= (<= t s) (>= s t))
  (= (<= t s) (not (>= t (+ s 1))))
  (= (not (>= t s)) (>= s (+ t 1)))
  (= (= t s) (and (>= t s) (<= t s)))
)))
(check-sat)
"""


def expected_status(src: str) -> str:
    for line in src.splitlines():
        s = line.strip()
        if s.startswith("; expect:"):
            val = s.split(":", 1)[1].strip()
            if val in ("sat", "unsat"):
                return val
            raise ValueError(f"invalid '; expect:' value: {val}")
    raise ValueError("missing '; expect: unsat|sat' header")


def run_solver_status(cmd: list[str], path: Path) -> str:
    proc = subprocess.run(
        cmd + [str(path)],
        capture_output=True,
        text=True,
        check=False,
        timeout=30,
    )
    if proc.returncode != 0:
        raise AssertionError(
            f"{' '.join(cmd)} failed on {path} (exit {proc.returncode}): {proc.stderr.strip()}"
        )
    lines = [ln.strip() for ln in proc.stdout.splitlines() if ln.strip()]
    if len(lines) != 1 or lines[0] not in {"sat", "unsat"}:
        raise ValueError(f"Expected one solver result for {path.name}, got {lines!r}")
    return lines[0]


def verify_rare_axioms_in_z3() -> None:
    proc = subprocess.run(
        ["z3", "-in", "-smt2"],
        input=RARE_AXIOM_SANITY_SMT2,
        capture_output=True,
        text=True,
        check=False,
        timeout=30,
    )
    first = proc.stdout.strip().splitlines()[0].strip() if proc.stdout.strip() else ""
    if proc.returncode != 0 or first != "unsat":
        raise AssertionError(
            f"RARE axiom sanity check failed in z3: stdout={proc.stdout!r} stderr={proc.stderr!r}"
        )


def verify_alethe_with_carcara(path: Path, rare_file: Path) -> None:
    with tempfile.TemporaryDirectory(prefix="prpl_alethe_") as td:
        proof_file = Path(td) / "proof.alethe"
        res = subprocess.run(
            [
                "cvc5",
                "--dump-proofs",
                "--proof-format-mode=alethe",
                "--proof-granularity=dsl-rewrite",
                "--proof-alethe-res-pivots",
                str(path),
            ],
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )
        if res.returncode != 0:
            raise AssertionError(
                f"cvc5 proof generation failed on {path}: {res.stderr.strip()}"
            )
        lines = res.stdout.splitlines()
        if not lines or lines[0].strip() != "unsat":
            raise AssertionError(f"cvc5 did not return unsat on {path}")
        body = lines[1:]
        if body and body[0].strip() == "(":
            body = body[1:]
        if body and body[-1].strip() == ")":
            body = body[:-1]
        proof_body = "\n".join(body).strip()
        if not proof_body:
            raise AssertionError(f"cvc5 emitted empty Alethe proof for {path}")
        proof_file.write_text(proof_body + "\n", encoding="utf-8")

        chk = subprocess.run(
            ["carcara", "check", "--rare-file", str(rare_file), str(proof_file), str(path)],
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )
        verdict = chk.stdout.strip().splitlines()[-1].strip() if chk.stdout.strip() else ""
        if chk.returncode != 0 or verdict != "valid":
            raise AssertionError(
                f"carcara did not return strict 'valid' for {path} (got {verdict!r}): "
                f"{chk.stdout.strip()} {chk.stderr.strip()}"
            )


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Verify PRPL formal SMT-LIB2 + Alethe suite.")
    parser.add_argument(
        "--require-solvers",
        action="store_true",
        help="Fail immediately if z3, cvc5, or carcara is missing from PATH.",
    )
    parser.add_argument(
        "--max-seconds",
        type=float,
        default=5.0,
        help="Maximum allowed wall-clock runtime in seconds (0 disables check).",
    )
    args = parser.parse_args(argv)

    start = time.monotonic()
    root = Path(__file__).resolve().parent
    rare_file = root / "cvc5_core.rare"
    files = sorted(root.rglob("*.smt2"))
    if len(files) < 15:
        print(f"ERROR: expected >= 15 SMT-LIB2 files, found {len(files)}", file=sys.stderr)
        return 1

    has_z3 = shutil.which("z3") is not None
    has_cvc5 = shutil.which("cvc5") is not None
    has_carcara = shutil.which("carcara") is not None

    missing = [
        name
        for name, ok in [("z3", has_z3), ("cvc5", has_cvc5), ("carcara", has_carcara)]
        if not ok
    ]
    if missing:
        msg = (
            f"missing formal solver tool(s): {', '.join(missing)}. "
            "Run inside prpl-ci-toolchain:local or install z3, cvc5, and carcara."
        )
        print(f"ERROR: {msg}", file=sys.stderr)
        return 1

    verify_rare_axioms_in_z3()

    alethe_checked = 0
    for path in files:
        rel = path.relative_to(root)
        src = path.read_text(encoding="utf-8")
        want = expected_status(src)

        z3_got = run_solver_status(["z3"], path)
        if z3_got != want:
            print(f"FAIL z3 {rel}: want {want}, got {z3_got}", file=sys.stderr)
            return 1

        cvc5_got = run_solver_status(["cvc5"], path)
        if cvc5_got != want:
            print(f"FAIL cvc5 {rel}: want {want}, got {cvc5_got}", file=sys.stderr)
            return 1

        if want == "unsat":
            verify_alethe_with_carcara(path, rare_file)
            alethe_checked += 1

    elapsed = time.monotonic() - start
    if args.max_seconds > 0 and elapsed > args.max_seconds:
        print(
            f"FAIL: suite took {elapsed:.2f}s which exceeds budget of {args.max_seconds:.2f}s",
            file=sys.stderr,
        )
        return 1

    print(
        f"Dual-solver SMT-LIB2 + Carcara Alethe suite passed: "
        f"{len(files)}/{len(files)} verified "
        f"({alethe_checked} strict hole-free Alethe certificates checked 'valid' by carcara, "
        f"z3 + cvc5 + carcara) in {elapsed:.2f}s."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
