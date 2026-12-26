"""Independent negative controls for the local R21 qualification."""
from copy import deepcopy
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "benchmarks/collection_growth"))
import capture
import checks

HOST = {"cli": "7" * 64, "cpu": "test fixture"}


def point(key):
    case, engine, n = key
    sample = dict(checked=f"{n} {n}", elapsed_ns=100, mem_start=0, mem_used=n, mem_peak=n,
                  rss_after_build_bytes=4096, max_rss_bytes=n * 2)
    slots = dict(live=0, peak=n, acquired=n, released=n)
    profile = dict(mode=engine, slots=slots, os_rss_peak_bytes=n)
    result = dict(case=case, engine=engine, size=n, profile=profile,
                  samples=[deepcopy(sample) for _ in range(3)],
                  source=capture.digest(capture.program(case, n).encode()))
    if engine == "native":
        result["executable"] = "2" * 64
        profile["thread_peak_charged_bytes"] = n * 16
    else:
        slots.update(live=n, released=0)
        profile.update(vm_allocated_bytes=n * 16, vm_peak_bytes=n * 16,
                       collection_capacity_bytes=n * 32)
    return result


def candidate():
    return dict(baseline=False, host=HOST.copy(), address_limit=capture.ADDRESS_LIMIT,
                measurements=[point(key) for key in sorted(checks.WORK)])


class Growth(unittest.TestCase):
    def test_recorded_trust_result_replays_independently_of_live_compiler(self):
        artifact = (checks.HERE / "alpha8-trust.json").read_bytes()
        self.assertEqual(capture.digest(artifact),
                         "356e4b82a336373e374d34f084332ee08cefc4e6d7201522cd898784fbca730f")
        document = json.loads(artifact)
        self.assertEqual(document["host"]["cli"],
                         "25777817a25036525ab7f84a74e57d97e3248cb2036fc8e9022d24b640c5cef9")
        values = checks.validate(document, document["host"])
        self.assertEqual(set(values), checks.WORK)
        # Reproduce the allocator regression in the raw native slot report.
        original = checks.rows(document)["int", "native", 4000]
        original["profile"]["slots"].update(peak=9230, acquired=9230, released=9230)
        with self.assertRaisesRegex(ValueError, "int/native 2000->4000 storage_bytes grew"):
            checks.validate(document, document["host"])

    def test_old_compilers_cannot_become_candidates(self):
        for digest in (checks.ALPHA7_CLI, checks.CLI_DIGEST):
            data = candidate()
            data["host"]["cli"] = digest
            with self.assertRaisesRegex(ValueError, "wrong candidate"):
                checks.validate(data, data["host"])
        checks.validate(candidate(), HOST)

    def test_release_regressions_cannot_qualify(self):
        old = checks.previous()
        failed = {k for k, row in old.items() if "failed" in row}
        self.assertEqual(failed, {("set", "native", n) for n in (1000, 2000, 4000)}
                         | {("set", "vm", 4000)})
        for key in failed:
            with self.assertRaisesRegex(ValueError, "unsuccessful"):
                checks.summarize(old[key])
        table = checks.validate(candidate(), HOST)
        for n in checks.SIZES:
            key = "map", "native", n
            table[key]["mem_peak"] = checks.median(r["mem_peak"] for r in old[key]["samples"])
        with self.assertRaisesRegex(ValueError, "map/native.*grew"):
            checks.compare_growth(table)

    def test_doubling_bound_is_inclusive_for_both_steps(self):
        template = checks.validate(candidate(), HOST)
        self.assertEqual(len(template), 36)
        for case in checks.CASES:
            for engine in checks.ENGINES:
                for n in (2000, 4000):
                    for field in checks.PEAKS:
                        self.assert_boundary(template, case, engine, n, field)

    def assert_boundary(self, template, case, engine, n, field):
        table = deepcopy(template)
        current = table[case, engine, n]
        current[field] = table[case, engine, n // 2][field] * 5 // 2
        checks.compare_growth(table)
        current[field] += 1
        with self.assertRaisesRegex(ValueError, f"{case}/{engine}.*{field}"):
            checks.compare_growth(table)

    def test_rejects_empty_stale_and_duplicate_measurements(self):
        for run in ([], candidate()["measurements"][:-1], [point(("set", "native", 4000))] * 36):
            with self.assertRaises(ValueError):
                checks.validate(dict(candidate(), measurements=run), HOST)
        with self.assertRaises(ValueError):
            checks.validate(candidate(), dict(HOST, cli="0" * 64))
        with self.assertRaises(ValueError):
            checks.validate(dict(candidate(), baseline=True), HOST)

    def test_rejects_missing_peaks_wrong_results_and_unbalanced_profiles(self):
        for engine in checks.ENGINES:
            for mutate in corruptions():
                data = candidate()
                row = next(r for r in data["measurements"] if r["engine"] == engine)
                mutate(row)
                with self.assertRaises(ValueError):
                    checks.validate(data, HOST)
        self.assertEqual(len(checks.validate(candidate(), HOST)), 36)


def corruptions():
    return (
        lambda r: r.update(source="changed"),
        lambda r: r["samples"].pop(),
        lambda r: r["samples"][1].update(checked="1000 999"),
        lambda r: r["samples"][0].update(mem_peak=False),
        lambda r: r["samples"][2].pop("max_rss_bytes"),
        lambda r: r["profile"].update(mode="other"),
        lambda r: r["profile"]["slots"].update(released=1),
        lambda r: r["profile"]["slots"].update(peak=0),
        lambda r: r["profile"].update(thread_peak_charged_bytes=0, vm_peak_bytes=0),
        lambda r: r["profile"].pop("os_rss_peak_bytes"),
    )


if __name__ == "__main__":
    unittest.main()
