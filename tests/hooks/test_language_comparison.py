"""Verify the actual release comparison and all published charts against raw samples."""

import hashlib
import json
import math
from pathlib import Path
import statistics
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
BENCH = ROOT / "lang-bench-360"
sys.path[:0] = [str(ROOT / "scripts"), str(BENCH / "harness")]
import gen_charts as charts
import lang_bench_results as site
import lang_bench_tables as tables


def verify_samples(row):
    samples = row["samples_ms"]
    expected = {
        "p95_ms": sorted(samples)[math.ceil(len(samples) * 0.95) - 1],
        "mean_ms": statistics.mean(samples),
        "median_ms": statistics.median(samples),
        "min_ms": min(samples),
        "max_ms": max(samples),
        "stddev_ms": statistics.stdev(samples),
    }
    if any(row[key] != round(value, 3) for key, value in expected.items()):
        raise ValueError("Timing statistic differs from raw samples")
    if row["variance_ms2"] != round(statistics.variance(samples), 4):
        raise ValueError("Variance differs from raw samples")


def render(data):
    scores = charts.compute_radar_scores(data)
    images = {
        "perf_comparison.svg": charts.make_perf_svg(data),
        "memory_comparison.svg": charts.make_memory_svg(data),
        "radar_360.svg": charts.make_radar_svg(scores),
        "pareto_frontier.svg": charts.make_pareto_svg(data, scores),
        "wins_matrix.svg": charts.make_wins_matrix_svg(data, scores),
    }
    images["report.html"] = charts.make_report_html(data, *images.values())
    return images


class Comparison(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = json.loads((ROOT / site.RESULTS_FILE).read_bytes())

    def test_candidate(self):
        with candidate.open("rb") as binary:
            digest = hashlib.file_digest(binary, "sha256").hexdigest()
        site.verify_release(ROOT, self.data, digest)

    def test_results(self):
        sizes = {"w1_ingest": 3, "w2_signal": 3, "w3_ledger": 3,
                 "w4_concurrent": 1, "w5_edge": 2, "w6_radix": 6}
        for work, count in sizes.items():
            cases = self.data["verification_vectors"][work]
            self.assertEqual(len(cases), count)
            self.assertEqual(cases[site.TIMED_ARGUMENTS[work]], self.data["golden_outputs"][work])
            for variants in self.data["workloads"][work].values():
                for row in variants.values():
                    self.assertEqual(len(row["verified_arguments"]), count)
                    verify_samples(row)
                    with self.assertRaisesRegex(ValueError, "raw samples"):
                        verify_samples(dict(row, p95_ms=-1))

    def test_labels_and_measurements(self):
        timing = tables.measurements(self.data)
        self.assertEqual(timing.count("Baseline (ms)"), 6)
        self.assertEqual(timing.count("Optimized (ms)"), 6)
        self.assertNotIn("#", timing.split("W4 ·")[1].split("</table>")[0])
        first = timing.split("</tr>")[1]
        self.assertIn("#1 PRPL", first)
        self.assertIn("4882.801", first)
        self.assertIn("71.164", first)
        self.assertEqual(tables.measurements(self.data, True).count("Optimized (MiB)"), 2)
        builds = tables.builds(self.data)
        self.assertEqual(builds.count("Repeat (ms)"), 6)
        self.assertEqual(builds.count('<th scope="row">'), 84)
        self.assertIn(tables.SOURCE, (ROOT / "site/benchmarks/lang-bench-360/VISUALIZATIONS/report.html").read_text())
        pair = next(iter(self.data["workloads"]["w1_ingest"].values()))
        for value in (None, float("nan"), 0, False, -1):
            with self.assertRaises(ValueError):
                tables.check_measurements(dict(pair["optimized"], incr_compile_ms=value))

    def test_pages(self):
        images = render(self.data)
        folder = BENCH / "VISUALIZATIONS"
        self.assertEqual(set(images), {path.name for path in folder.iterdir()})
        for name, content in images.items():
            self.assertEqual((folder / name).read_bytes(), content.encode(), name)
            published = site.portal_report(content, self.data) if name == "report.html" else content
            page = ROOT / "site/benchmarks/lang-bench-360/VISUALIZATIONS" / name
            self.assertEqual(page.read_bytes(), published.encode(), name)
        self.assertEqual((BENCH / "RESULTS_TABLE.md").read_bytes(), charts.table(self.data).encode())


if __name__ == "__main__":
    candidate = Path(sys.argv.pop(1))
    unittest.main()
