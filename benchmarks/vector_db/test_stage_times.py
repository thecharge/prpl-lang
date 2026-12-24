"""Check timing receipts before publishing the diagnostic charts."""
from pathlib import Path
import sys
import unittest

from stage_times import concurrent_spans, validate_run

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from performance_lab import concurrency_chart, handler_overlap


class StageTimes(unittest.TestCase):
    def test_scoped_http_traces_and_background_work(self):
        def span(name, trace, start, end, parent=None):
            return dict(name=name, trace_id=trace, node_id="server", span_id=name,
                        parent_span_id=parent, start_time_unix_nano=start, end_time_unix_nano=end)

        spans = [
            span("program", "root", 0, 100),
            span("ingest.quantize", "root", 6, 8),
            span("index.plan_neighbors", "root", 8, 11),
            span("index.publish_edges", "root", 11, 12),
            span("http.decode_put", "setup", 1, 2),
            span("http.decode_put", "upload", 2, 3),
            span("ingest.http", "upload", 3, 7),
            span("ingest.parse", "upload", 4, 5, "ingest.http"),
            span("ingest.slab_write", "upload", 5, 6, "ingest.http"),
            span("http.decode_body", "query", 12, 13),
            span("search.parse_query", "query", 13, 14),
            span("search.walk_layer", "query", 14, 17),
            span("search.rerank", "query", 17, 18),
        ]
        for i, changes in [(1, dict(trace_id="other")), (3, dict(node_id="other")),
                           (7, dict(parent_span_id="other")), (8, dict(end_time_unix_nano=8)),
                           (10, dict(trace_id="upload")), (12, dict(end_time_unix_nano=101))]:
            with self.subTest(i=i), self.assertRaises(ValueError):
                validate_run(spans[:i] + [dict(spans[i], **changes)] + spans[i+1:], "server")
        for broken in (spans[1:], spans[:-1], spans + spans[:1]):
            with self.assertRaises(ValueError):
                validate_run(broken, "server")
        validate_run(spans, "server")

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
