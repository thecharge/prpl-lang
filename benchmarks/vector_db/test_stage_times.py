"""Check timing receipts before publishing the diagnostic charts."""
from pathlib import Path
import sys
import unittest

from stage_times import concurrent_spans

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from performance_lab import concurrency_chart, handler_overlap


class StageTimes(unittest.TestCase):
    def test_idle_time_and_touching_boundaries(self):
        intervals = [(8, 10), (0, 3), (2, 4), (3, 5), (2, 5)]
        self.assertEqual(concurrent_spans(intervals), [(1, 4), (2, 1), (3, 2)])
        for endpoints in [(-1, 0), (1, 0), (2, 2)]:
            with self.assertRaises(ValueError):
                concurrent_spans([endpoints])

    def test_incomplete_or_inconsistent_receipt(self):
        raw = (ROOT / "benchmarks/vector_db/results/lab/prefix.txt").read_text()
        active = int(raw.split("index_active_ns ")[1].split()[0])
        row = next(line for line in raw.splitlines() if line.startswith("concurrent_index_spans "))
        self.assertIn("index-overlap", concurrency_chart(raw, active))
        for bad in (raw.replace(row, ""), raw + row + "\n", raw.replace("index.plan_neighbors", "absent")):
            with self.assertRaises(ValueError):
                concurrency_chart(bad, active)
        with self.assertRaises(ValueError):
            handler_overlap(raw.replace("index_handler_overlap_ns", "absent"))


if __name__ == "__main__":
    unittest.main()
