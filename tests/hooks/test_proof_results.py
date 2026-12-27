"""Reject partial proofs, unrelated errors, and contradictory solver results."""

from pathlib import Path
from tempfile import TemporaryDirectory
import os
import subprocess
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "formal/smt-alethe"))
sys.path.insert(0, str(ROOT / "scripts"))
from verify import run_solver_status
from verify_proof_reference import GUIDE, render, runtime_bounds


class ProofResults(unittest.TestCase):
    def test_reference_tracks_the_runtime_bounds_and_requires_all_harnesses(self):
        script = (ROOT / "scripts/verify_runtime_c11.sh").read_text()
        with self.assertRaisesRegex(ValueError, "Incomplete runtime"):
            runtime_bounds(script.replace("--unwinding-assertions", ""))
        with self.assertRaisesRegex(ValueError, "Incomplete runtime"):
            runtime_bounds("\n".join(line for line in script.splitlines() if "harness_tree.c" not in line))
        changed = runtime_bounds(script.replace("--unwind 18 ", "--unwind 17 "))
        self.assertNotIn(changed, GUIDE.read_text())
        self.assertEqual(render(ROOT), GUIDE.read_text())

    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.directory = Path(temp.name)
        self.env = dict(os.environ, PATH=f"{temp.name}:{os.environ['PATH']}")
        self.env.pop("PRPL_RELEASE_ID", None)
        self.solver = """case "$1" in
          */neg_*) echo sat ;;
          *) echo unsat ;;
        esac"""
        self.alive = """case "$2" in
          */neg_*) printf '%s\\n' 'ERROR: Value mismatch for i64 %res' 'Example:' 'Source value: 1' 'Target value: 0' ;;
          *) grep '^Name:' "$2" | while read -r name; do echo 'Transformation seems to be correct!'; done ;;
        esac"""
        for name in ("z3", "cvc5"):
            self.tool(name, self.solver)
        self.tool("alive", self.alive)

    def tool(self, name, script):
        path = self.directory / name
        path.write_text("#!/bin/sh\n" + script + "\n")
        path.chmod(0o700)

    def validate(self):
        return subprocess.run([sys.executable, "-B", ROOT / "formal/ir-val/validate_refinement.py"],
                              cwd=ROOT, env=self.env, capture_output=True, timeout=30)

    def test_ir_controls_reject_unrelated_failures_and_recover(self):
        self.assertEqual(self.validate().returncode, 0)
        for name, bad, original in (
            ("alive", self.alive.replace("Value mismatch", "Parser failure"), self.alive),
            ("alive", self.alive.replace("grep '^Name:'", "grep -m1 '^Name:'"), self.alive),
            ("z3", self.solver + "\nexit 2", self.solver),
            ("cvc5", self.solver + "\necho unknown", self.solver),
        ):
            self.tool(name, bad)
            self.assertNotEqual(self.validate().returncode, 0, name)
            self.tool(name, original)
            self.assertEqual(self.validate().returncode, 0)

    def test_mull_requires_one_score_and_successful_exit(self):
        for score, code, accepted in [
            ("100%", 1, False), ("", 0, False), ("79%", 0, False), ("101%", 0, False),
            ("90%\\nMutation score: 100%", 0, False), ("80%", 0, True), ("100%", 0, True),
        ]:
            with self.subTest(score=score, code=code):
                self.tool("docker", f'printf "Mutation score: %b\\n" "{score}"\nexit {code}')
                result = subprocess.run(["bash", "scripts/verify_runtime_mutations.sh"], cwd=ROOT,
                                        capture_output=True, timeout=15, env=self.env)
                self.assertEqual(result.returncode == 0, accepted, result)

    def test_smt_rejects_multiple_verdicts(self):
        solver = [str(self.directory / "z3")]
        self.tool("z3", "echo unsat; echo sat")
        with self.assertRaisesRegex(ValueError, "one solver result"):
            run_solver_status(solver, self.directory / "test.smt2")
        self.tool("z3", self.solver)
        self.assertEqual(run_solver_status(solver, self.directory / "test.smt2"), "unsat")


if __name__ == "__main__":
    unittest.main()
