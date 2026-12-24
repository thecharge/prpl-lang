"""Outage and healthy rates require independent observations."""
from copy import deepcopy
from pathlib import Path
import json
import shutil
import sys
import tempfile
import unittest
from zipfile import ZipFile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from gauntlet_lab import gateway_bars
import gateway_results as site

ROOT = Path(__file__).resolve().parents[2]
BASE = ROOT/site.BASE


class ServiceResults(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.proxy = json.loads((BASE/"comparison.json").read_text())
        with ZipFile(BASE/"samples.zip") as archive:
            cls.parts = {n: archive.read(n) for n in archive.namelist()}

    def test_examples_link(self):
        section = site.section(ROOT)
        self.assertIn('id="gateway-api"', section)
        self.assertIn("Original lookup workload", section)
        self.assertIn("Mixed API workload", section)
        self.assertIn("examples/README.html#gateway", section)
        self.assertIn("benchmarks.html#gateway-api", (ROOT/"examples/README.md").read_text())

    def test_changed_source(self):
        identity = json.loads(self.parts["identity.json"])
        identity["sources"]["examples/gateway/server.prpl"] = "0"*64
        with self.assertRaisesRegex(ValueError, "source identity"):
            site.evidence.verify(self.parts | {"identity.json": json.dumps(identity)})
        site.evidence.verify(self.parts)

    def test_actual_configuration(self):
        with tempfile.TemporaryDirectory() as work:
            tmp = Path(work)
            for name in site.compare_reports.TEMPLATES:
                shutil.copyfile(BASE/name, tmp/name)
            for name in ["report.nginx", "report.envoy.yaml"]:
                path = tmp/name
                path.write_bytes(path.read_bytes().replace(b"128", b"127"))
                with self.assertRaisesRegex(ValueError, "report"):
                    site.compare_reports.check_templates(tmp)
                shutil.copyfile(BASE/name, path)
                site.compare_reports.check_templates(tmp)

    def test_unmatched_limits(self):
        for key in ["workers", "active_limit", "clients", "tls", "digest", "upstream_attempts",
                    "response_bytes", "path", "window", "access_log", "protocol", "close"]:
            report = deepcopy(self.proxy)
            report["runs"][1]["policy"][key] = None
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "policy"):
                site.compare_reports.verify(report)
        site.compare_reports.verify(self.proxy)

    def test_missing_and_repeated(self):
        for key in ("requests", "accepted", "finished", "closed"):
            report = deepcopy(self.proxy)
            report["runs"][2]["origin"][key] += 1
            with self.assertRaisesRegex(ValueError, "origin counts"):
                site.compare_reports.verify(report)
        report = deepcopy(self.proxy)
        report["runs"][0]["lanes"][0].pop()
        with self.assertRaisesRegex(ValueError, "sample count"):
            site.compare_reports.verify(report)

    def test_corrupt_effect(self):
        data = json.loads(self.parts["mixed.json"])
        data["journal"]["key-order-0.json"]["credit"] += 1
        with self.assertRaisesRegex(ValueError, "posting"):
            site.evidence.check_mixed(data)

    def test_incomplete_measurement(self):
        samples = site.evidence.decode(self.parts)
        samples["results"].pop()
        with self.assertRaisesRegex(ValueError, "missing or duplicate"):
            site.evidence.check_original(samples)
        samples = site.evidence.decode(self.parts)
        samples["gateway"]["failoverLoadRps"] = samples["gateway"]["rps"]
        with self.assertRaisesRegex(ValueError, "outage rate"):
            site.evidence.check_original(samples)


class GatewayChart(unittest.TestCase):
    def test_missing(self):
        for report in [{"rps": 50}, {"rps": 50, "failoverLoadRps": None}]:
            self.assertEqual([row["value"] for row in gateway_bars(report)], [50])

    def test_measured(self):
        for rate in [0, 27]:
            bars = gateway_bars({"rps": 50, "failoverLoadRps": rate})
            self.assertEqual([row["value"] for row in bars], [50, rate])

    def test_invalid(self):
        for rate in [False, "1", -1, float("nan"), float("inf")]:
            with self.assertRaises(ValueError):
                gateway_bars({"rps": 50, "failoverLoadRps": rate})


if __name__ == "__main__":
    unittest.main()
