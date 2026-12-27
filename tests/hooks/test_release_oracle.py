"""An oracle failure must stop delivery even if the model threshold would pass."""
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "benchmarks/constrained_decoding"))
import run_benchmark as benchmark


class Oracle(unittest.TestCase):
    def test_exact_inventory_failure_and_recovery(self):
        rows = benchmark.generate_50_tasks()
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            corpus = folder / "tasks.json"
            corpus.write_text(json.dumps(rows[:-1] + rows[:1]))
            with (patch.object(benchmark, "TASKS_PATH", corpus),
                  patch.object(sys, "argv", ["benchmark", "--mode", "oracle"]),
                  patch.dict(os.environ, PRPL_RELEASE_EVIDENCE=work)):
                with self.assertRaisesRegex(ValueError, "altered"):
                    benchmark.main()
                corpus.write_text(json.dumps(rows))
                def check(_cli, source, _expected):
                    return (False, "mismatch") if source == rows[-1]["reference"] else (True, "ok")
                with patch.object(benchmark, "eval_program", check):
                    self.assertEqual(benchmark.main(), 1)
                result = folder / "oracle.json"
                self.assertFalse(json.loads(result.read_text())[-1]["passed"])
                with patch.object(benchmark, "eval_program", return_value=(True, "ok")):
                    self.assertEqual(benchmark.main(), 0)
                data = json.loads(result.read_text())
                self.assertEqual([x["id"] for x in data], [x["id"] for x in rows])
                self.assertTrue(all(x["passed"] for x in data))


if __name__ == "__main__":
    unittest.main()
