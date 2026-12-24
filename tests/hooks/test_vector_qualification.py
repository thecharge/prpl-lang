"""Only a locally authenticated, complete comparison can qualify the candidate."""

import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "scripts"))
import release_receipts as receipts
import vector_qualification as gate
from vector_evidence import qualify_100k, reviewed_comparison
from vector_inputs import registry_entry, verify_inputs


class IndexTiming(unittest.TestCase):
    def test_concurrent_segments_count_once(self):
        from benchmarks.vector_db.stage_times import index_window
        planning = [(20, 30), (10, 25), (50, 55)]
        publication = [(28, 32), (31, 40)]
        self.assertEqual(index_window(planning, publication), (35, 2))

    def test_same_stage_concurrency_cannot_mask_serial_publication(self):
        from benchmarks.vector_db.stage_times import index_window
        self.assertEqual(index_window([(10, 20), (10, 20)], [(20, 35)]), (25, 0))
        with self.assertRaises(ValueError):
            index_window([(22, 21)], [(30, 35)])


class DatasetIdentity(unittest.TestCase):
    def test_reviewed_snapshot_rejects_missing_or_replaced_observations(self):
        source = ROOT / "benchmarks/vector_db/results/dbpedia-100k/alpha8"
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work) / "comparison"
            shutil.copytree(source, folder)
            rows = reviewed_comparison(folder)
            with self.assertRaises(ValueError):
                qualify_100k(rows["PRPL"])
            for path in sorted(folder.iterdir()):
                data = path.read_bytes()
                path.unlink()
                with self.assertRaises(ValueError):
                    reviewed_comparison(folder)
                path.write_bytes(data + b" ")
                with self.assertRaises(ValueError):
                    reviewed_comparison(folder)
                path.write_bytes(data)
            for row in rows["PRPL"]:
                row["peakKiB"] -= 1
            summary = folder / (row["name"] + ".json")
            summary.write_text(json.dumps(rows["PRPL"]))
            with self.assertRaises(ValueError):
                reviewed_comparison(folder)
            shutil.copy2(source / summary.name, summary)
            self.assertEqual(reviewed_comparison(source), reviewed_comparison(folder))

    def test_filtered_helpers_receive_only_local_import_and_worker_settings(self):
        with tempfile.TemporaryDirectory() as work, patch.object(gate.subprocess, "run") as run:
            gate.compare_all(Path("server"), Path(work) / "results", gate.LARGE_MIN_KIB)
        helpers = [call for call in run.call_args_list if call.args[0][0] == gate.RUNNER / ".venv/bin/python"]
        self.assertEqual([call.args[0][2].name for call in helpers],
                         ["score_gate.py", "prefix_gate.py", "filtered_inputs.py", "check_filtered.py"])
        for call in helpers:
            self.assertTrue(call.kwargs["check"])
            self.assertEqual(call.kwargs["env"], dict(PYTHONPATH=str(gate.RUNNER), OPENBLAS_NUM_THREADS="2"))

    def test_both_sizes_and_redirects(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            registry = root / "datasets/datasets.json"
            expected = {}
            entries = []
            for size in ("100K", "1M"):
                item = registry_entry(size)
                entries.append(item)
                folder = registry.parent / item["path"]
                folder.mkdir(parents=True)
                data = folder / "vectors.npy"
                data.write_bytes(size.encode())
                expected[size] = {data.name: receipts.digest(data)}
            registry.write_text(json.dumps(entries))
            verify_inputs(root, expected)
            for altered in ([entries[0]], entries + [item], [entries[0], dict(item, path="../outside")],
                            [entries[0], dict(item, distance="dot")]):
                registry.write_text(json.dumps(altered))
                with self.assertRaisesRegex(ValueError, "registry entry"):
                    verify_inputs(root, expected)
            registry.write_text(json.dumps(entries))
            data.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "Incorrect DBpedia data"):
                verify_inputs(root, expected)
            folder.rename(root / "elsewhere")
            folder.symlink_to(root / "elsewhere")
            with self.assertRaisesRegex(ValueError, "Redirected"):
                verify_inputs(root, expected)


class VectorGate(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        trust = patch.object(receipts, "TRUST", root / "keys")
        trust.start()
        self.addCleanup(trust.stop)
        self.receipt = root / "receipt.json"
        self.inputs = {"commit": "fixture", "compiler": "test"}
        self.rows = [dict(name=name+"-rest-sq8-m64-ef512", target=target, parallel=clients, recall=1, ef=64,
                          upload=1,uploadAndIndex=2,peakKiB=2,rps=360 if clients == 1 else 1270,mean_time=1,p95_time=2,p99_time=3)
                     for name in ("qdrant", "prpl") for target in (0.95, 0.99) for clients in (1, 100)]
        self.results = root / "reports"
        self.results.mkdir()
        (self.results / "available-kib").write_text(str(gate.LARGE_MIN_KIB))
        self.samples = [f"elapsed_s {i*60} queries {i*5000} upserts {i} payloads {i} snapshots {i+1} VmRSS_KiB 1000"
                        for i in range(16)]
        (self.results / "soak.log").write_text("\n".join(self.samples + ["Mixed soak passed: fixture"]))
        self.cases = {"100K":"dbpedia-openai-100K-1536-angular", "1M":"dbpedia-openai-1M-1536-angular"}
        self.cases.update({k:f"prpl-dbpedia-100k-{k}-per-1000" for k in ("100","10","1")})
        for label in self.cases:
            folder = self.results / label
            folder.mkdir()
            for engine in ("prpl", "qdrant"):
                self.raw_reports(folder, self.cases[label], engine)
        self.save()

    @staticmethod
    def raw_reports(folder, dataset, engine):
        name = engine + "-rest-sq8-m64-ef512"
        base = dict(experiment=name, dataset=dataset, engine="qdrant_native")
        params = dict(base, parallel=16, batch_size=1024, hnsw_config=dict(m=64, ef_construct=512),
                      quantization_config=dict(scalar=dict(type="int8", quantile=0.99, always_ram=True)))
        upload = dict(params=params, results=dict(total_time=2, upload_time=1))
        (folder / f"{name}-{dataset}-upload-0.json").write_text(json.dumps(upload))
        rows = []
        for clients in (1, 100):
            for width in (64, 128):
                config = dict(exact=False, hnsw_ef=width, quantization=dict(rescore=True, oversampling=4))
                params = dict(base, config=config, parallel=clients, top=10)
                metrics = dict(rps=(360 if clients == 1 else 1270) if width == 64 else 3, mean_time=1, p95_time=2, p99_time=3)
                raw = dict(params=params, results=dict(metrics, total_time=4, mean_precisions=1))
                (folder / f"{name}-{dataset}-search-{len(rows)}.json").write_text(json.dumps(raw))
                rows.append(dict(metrics, ef=width, parallel=clients, dataset=dataset, name=name,
                                 upload=1, uploadAndIndex=2, peakKiB=2, recall=1))
        (folder / f"{name}.json").write_text(json.dumps(rows))

    def test_failed_prefix_blocks_comparison(self):
        with patch.object(gate.subprocess, "run", side_effect=[None, RuntimeError("prefix")]) as run:
            with self.assertRaisesRegex(RuntimeError, "prefix"):
                gate.compare_all(Path("server"), self.results / "failed", 0)
        self.assertEqual([call.args[0][2].name for call in run.call_args_list], ["score_gate.py", "prefix_gate.py"])

    def test_failed_scores_block_timing(self):
        with patch.object(gate.subprocess, "run", side_effect=RuntimeError("scores")) as run:
            with self.assertRaisesRegex(RuntimeError, "scores"):
                gate.compare_all(Path("server"), self.results / "failed", 0)
        run.assert_called_once()
        self.assertEqual(run.call_args.args[0][2].name, "score_gate.py")

    def test_serial_floor_cannot_be_met_by_the_second_row(self):
        passed = dict(upload=9.999, uploadAndIndex=39.6, peakKiB=1677721, rps=360, recall=0.997)
        parallel = dict(passed, rps=1270)
        qualify_100k([passed, passed, parallel, parallel])
        for miss in (dict(upload=10), dict(uploadAndIndex=39.61), dict(peakKiB=1677722),
                     dict(rps=359.99), dict(uploadAndIndex=120), dict(rps=249.99),
                     dict(recall=0.98999), dict(recall=0.99699)):
            with self.assertRaisesRegex(ValueError, "ef=64"):
                qualify_100k([{**passed, **miss}, passed, parallel, parallel])
        with self.assertRaisesRegex(ValueError, "ef=64"):
            qualify_100k([passed, passed, dict(parallel, rps=1269.99), parallel])

    def test_substituted_upstream_evidence(self):
        path = next((self.results / "100K").glob("*-search-0.json"))
        raw = json.loads(path.read_bytes())
        raw["results"]["rps"] += 1
        path.write_text(json.dumps(raw))
        with self.assertRaisesRegex(ValueError, "raw results"):
            gate.reports(self.results)

    def test_slower_qualifying_run_is_not_the_winner(self):
        self.rows[0].update(ef=128, rps=3)
        self.save()
        with self.assertRaisesRegex(ValueError, "fastest qualifying"):
            gate.reports(self.results)

    def save(self):
        for label, dataset in self.cases.items():
            rows = [dict(row,dataset=dataset) for row in self.rows]
            (self.results / label / "scoreboard.json").write_text(json.dumps(rows))

    def test_missing_filter_large_or_telemetry(self):
        for label in ("1","10","100","1M"):
            (self.results / label / "scoreboard.json").unlink()
            with self.assertRaises(FileNotFoundError):
                gate.reports(self.results)
            self.save()
        (self.results / "soak.log").write_text("\n".join(self.samples[:-1] + ["Mixed soak passed: fixture"]))
        with self.assertRaises(ValueError):
            gate.reports(self.results)

    def test_unmeasured_latency_rejected(self):
        self.rows[0]["p99_time"] = 0
        self.save()
        with self.assertRaises(ValueError):
            gate.reports(self.results)

    def test_missing_failed_and_duplicate(self):
        with self.assertRaises(FileNotFoundError):
            gate.verify(self.inputs, self.receipt)
        self.rows[0]["recall"] = 0.94
        self.save()
        with self.assertRaises(ValueError):
            gate.reports(self.results)
        self.rows[0] = self.rows[1]
        self.save()
        with self.assertRaises(ValueError):
            gate.reports(self.results)

    def test_stale_tampered_and_valid(self):
        files = gate.reports(self.results)
        folder = self.results.rename(self.receipt.parent / receipts.fingerprint(files))
        receipts.seal(self.receipt, gate.PURPOSE, dict(inputs=self.inputs, files=files))
        with self.assertRaisesRegex(ValueError, "executable digest"):
            gate.verify(self.inputs, self.receipt)
        receipts.seal(self.receipt, gate.PURPOSE, dict(inputs=self.inputs, files=files, server="a"*64))
        gate.verify(self.inputs, self.receipt)
        for key in self.inputs:
            with self.assertRaises(ValueError):
                gate.verify({**self.inputs, key:"changed"}, self.receipt)
        (folder / "soak.log").write_text("changed")
        with self.assertRaises(ValueError):
            gate.verify(self.inputs, self.receipt)
        self.receipt.write_text(self.receipt.read_text().replace("fixture", "tampered"))
        with self.assertRaises(ValueError):
            gate.verify(self.inputs, self.receipt)


if __name__ == "__main__":
    unittest.main()
