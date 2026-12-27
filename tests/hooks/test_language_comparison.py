"""Verify the actual release comparison and all published charts against raw samples."""

from copy import deepcopy
import hashlib
from html import escape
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
        self.assertEqual(tables.measurements(self.data, True).count("Optimized (MiB)"), 2)
        builds = tables.builds(self.data)
        self.assertEqual(builds.count("Repeat (ms)"), 6)
        self.assertEqual(builds.count('<th scope="row">'), 2 * len(self.data["toolchains"]) * len(tables.TITLES))
        self.assertIn(tables.source_url(self.data), (ROOT / "site/benchmarks/lang-bench-360/VISUALIZATIONS/report.html").read_text())
        pair = next(iter(self.data["workloads"]["w1_ingest"].values()))
        for value in (None, float("nan"), 0, False, -1):
            with self.assertRaises(ValueError):
                tables.check_measurements(dict(pair["optimized"], incr_compile_ms=value))

    def test_timing_notes_follow_samples_and_worker_evidence(self):
        data = deepcopy(self.data)
        signal = data["workloads"]["w2_signal"]["prpl"]["optimized"]
        signal["samples_ms"] = [10.125, 19.875] + [16.0] * 8
        timing = tables.measurements(data)
        self.assertIn("10 runs · 10.125–19.875 ms", timing)
        self.assertIn("Rank compares medians in this run", timing)
        self.assertIn("started eight workers", timing)
        self.assertNotIn("timing-note", tables.measurements(data, True))
        del data["workloads"]["w4_concurrent"]["prpl"]["baseline"]["worker_ids"]
        self.assertNotIn("started eight workers", tables.measurements(data))

    def test_source_links(self):
        version = self.data["toolchains"]["prpl"]["compiler"].split()[1]
        method = (ROOT / "site/benchmarks/lang-bench-360/METHODOLOGY.md").read_text()
        for path in (site.ROSTER, *(site.BENCH_DIR / "harness" / p for p in
                    ("bench_runner.py", "reference.py", "historical_estimates.json"))):
            self.assertIn(f"/blob/v{version}/{path})", method)
        sample = deepcopy(self.data)
        sample["toolchains"]["prpl"]["compiler"] = "prpl 2.0.0-rc.3"
        self.assertIn("/tree/v2.0.0-rc.3/", tables.source_url(sample))
        sample["toolchains"]["prpl"]["compiler"] += "/main"
        with self.assertRaises(ValueError):
            tables.source_url(sample)

    def assert_rows(self, data, memory):
        rendered = tables.measurements(data, memory)
        work = ("w1_ingest", "w5_edge") if memory else tuple(tables.TITLES)
        for key, block in zip(work, rendered.split("<tbody>")[1:], strict=True):
            rows = block.split("</tbody>")[0].split("</tr>")[:-1]
            pairs = data["workloads"][key]
            def values(name):
                for phase in ("baseline", "optimized"):
                    sample = pairs[name][phase]
                    yield sample["peak_rss_kib"] / 1024 if memory else round(statistics.median(sample["samples_ms"]), 3)
            ranked = key != "w4_concurrent"
            expected = sorted(pairs, key=lambda name: list(values(name))[1] if ranked else name)
            scores = {name: list(values(name))[1] for name in expected}
            for name, row in zip(expected, rows, strict=True):
                i = 1 + sum(value < scores[name] for value in scores.values())
                prefix = f"#{i} " if ranked else ""
                self.assertIn(f'>{prefix}{escape(data["toolchains"][name]["name"])}</th>', row)
                self.assertEqual(" winner" in row, i == 1 and ranked)
                cells = "".join(f"<td>{value:.2f}</td>" if memory else f"<td>{value:.3f}</td>" for value in values(name))
                self.assertTrue(row.endswith(cells), row)

    def test_table_tracks_changed_winner_and_ties(self):
        for memory in (False, True):
            self.assert_rows(self.data, memory)
        changed = deepcopy(self.data)
        pairs = changed["workloads"]["w1_ingest"]
        first, second = sorted(pairs, key=lambda k: pairs[k]["optimized"]["median_ms"])[:2]
        for ms in (pairs[first]["optimized"]["median_ms"] / 2, pairs[first]["optimized"]["median_ms"]):
            item = pairs[second]["optimized"]
            item["median_ms"] = round(ms, 3)
            item["samples_ms"] = [ms] * item["runs"]
            self.assert_rows(changed, False)
        self.assert_rows(self.data, False)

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
