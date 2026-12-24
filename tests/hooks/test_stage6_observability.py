"""Stage 6 observability checks for OBS1 (timestamps), OBS3 (reserved keys), and OBS4 (log levels)."""
import json
from pathlib import Path
import sys
import time
import unittest

import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()

MODES = [("--vm",), (), ("--optimize",)]


class LogObservability(engines.Engines):
    def run_source(self, mode, source, extra_env=None):
        path = self.work / "main.prpl"
        path.write_text(source)
        env = None
        if extra_env:
            import os
            env = os.environ.copy()
            env.update(extra_env)
        import subprocess
        res = subprocess.run(
            [str(engines.CLI), "run", "--level", "2", *mode, str(path)],
            cwd=self.work,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(res.returncode, 0, res.stderr or res.stdout)
        return res.stdout, res.stderr

    def test_obs1_unix_epoch_ms(self):
        source = "use `std/log`\nlet line = log.info(`tick`)\nprint(line)\n"
        for mode in MODES:
            with self.subTest(mode=mode):
                before_ms = int(time.time() * 1000) - 5000
                out, err = self.run_source(mode, source, {"PRPL_LOG_LEVEL": "info"})
                after_ms = int(time.time() * 1000) + 5000
                data = json.loads(out.splitlines()[-1])
                self.assertEqual(data["level"], 30)
                self.assertEqual(data["msg"], "tick")
                self.assertGreaterEqual(data["time"], before_ms)
                self.assertLessEqual(data["time"], after_ms)

    def test_obs3_reserved_key_collisions(self):
        source = (
            "use `std/log`\n"
            "let line = log.warn(`hi`, { level: `user`, time: 42, msg: `override`, ok: 1 })\n"
            "print(line)\n"
        )
        for mode in MODES:
            with self.subTest(mode=mode):
                out, _ = self.run_source(mode, source, {"PRPL_LOG_LEVEL": "info"})
                data = json.loads(out.splitlines()[-1])
                self.assertEqual(data["level"], 40)
                self.assertEqual(data["msg"], "hi")
                self.assertGreater(data["time"], 1_700_000_000_000)
                self.assertEqual(data["field_level"], "user")
                self.assertEqual(data["field_time"], 42)
                self.assertEqual(data["field_msg"], "override")
                self.assertEqual(data["ok"], 1)

    def test_obs4_invalid_level_and_env_warning(self):
        source = (
            "use `std/log`\n"
            "let _ = log.set_level(`warn`) or exit `unexpected`\n"
            "let bad = log.set_level(`bogus`) or `caught`\n"
            "let suppressed = log.info(`hidden`)\n"
            "let shown = log.warn(`visible`)\n"
            "print(bad)\n"
            "print(suppressed)\n"
            "print(shown)\n"
        )
        for mode in MODES:
            with self.subTest(mode=mode):
                out, err = self.run_source(mode, source, {"PRPL_LOG_LEVEL": "nonsense"})
                self.assertIn("PRPL_LOG_LEVEL", err)
                lines = out.splitlines()
                self.assertEqual(lines[-3], "caught")
                self.assertEqual(lines[-2], "")
                data = json.loads(lines[-1])
                self.assertEqual(data["level"], 40)
                self.assertEqual(data["msg"], "visible")

    def test_obs7_span_completion_on_unwind(self):
        source = (
            "@isolate\n"
            "@span(`risky`)\n"
            "fn risky(x: int): int {\n"
            "  return div(100, x)\n"
            "}\n"
            "let r = risky(0) or -1\n"
            "let ok = risky(5) or -1\n"
            "print(r)\n"
            "print(ok)\n"
        )
        for mode in [("--vm",), ()]:
            with self.subTest(mode=mode):
                out, err = self.run_source(mode, source, {"PRPL_OTEL_MODE": "stream"})
                self.assertEqual(out.splitlines(), ["-1", "20"])
                spans = [json.loads(line) for line in err.splitlines() if line.startswith("{")]
                risky_spans = [s for s in spans if s["name"] == "risky"]
                self.assertEqual(len(risky_spans), 2, spans)
                prog_spans = [s for s in spans if s["name"] == "program"]
                self.assertEqual(len(prog_spans), 1, spans)

    def test_obs8_obs9_obs11_tracing_modes_and_warnings(self):
        import os, subprocess
        pkg = self.work / "otel_pkg"
        pkg.mkdir()
        (pkg / "pkg.toml").write_text('[package]\nname = "otel_pkg"\nversion = "0.1.0"\n')
        (pkg / "cluster.toml").write_text('[otel]\nmode = "stream"\n')
        (pkg / "main.prpl").write_text(
            "@span(`work`)\nfn work(): int { return 7 }\nprint(work())\n"
        )
        bin_path = pkg / "app"
        res = subprocess.run(
            [str(engines.CLI), "build", str(pkg / "main.prpl"), "-o", str(bin_path)],
            cwd=pkg, capture_output=True, text=True, check=False,
        )
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)

        # OBS8 + OBS11: standalone binary honors baked cluster.toml stream mode & keeps stdout clean
        clean_env = {k: v for k, v in os.environ.items() if not k.startswith("PRPL_OTEL_")}
        r1 = subprocess.run([str(bin_path)], cwd=pkg, env=clean_env, capture_output=True, text=True)
        self.assertEqual(r1.returncode, 0, r1.stderr)
        self.assertEqual(r1.stdout.strip(), "7")
        spans = [json.loads(l) for l in r1.stderr.splitlines() if l.startswith("{")]
        names = [s["name"] for s in spans]
        self.assertEqual(names.count("work"), 1, spans)
        self.assertEqual(names.count("program"), 1, spans)

        # OBS9: invalid PRPL_OTEL_MODE warns once and disables tracing
        bad_env = dict(clean_env, PRPL_OTEL_MODE="bogus")
        r2 = subprocess.run([str(bin_path)], cwd=pkg, env=bad_env, capture_output=True, text=True)
        self.assertEqual(r2.returncode, 0, r2.stderr)
        self.assertEqual(r2.stdout.strip(), "7")
        self.assertEqual(r2.stderr.count("PRPL_OTEL_MODE"), 1, r2.stderr)

        # OBS9: unwritable PRPL_OTEL_OUT warns once
        unwritable = dict(clean_env, PRPL_OTEL_MODE="file", PRPL_OTEL_OUT="/nonexistent_dir_prpl/spans.jsonl")
        r3 = subprocess.run([str(bin_path)], cwd=pkg, env=unwritable, capture_output=True, text=True)
        self.assertEqual(r3.returncode, 0, r3.stderr)
        self.assertEqual(r3.stderr.count("telemetry output"), 1, r3.stderr)

        # OBS9 recovery: quiet off mode produces no warnings or spans
        quiet = dict(clean_env, PRPL_OTEL_MODE="off")
        r4 = subprocess.run([str(bin_path)], cwd=pkg, env=quiet, capture_output=True, text=True)
        self.assertEqual(r4.returncode, 0, r4.stderr)
        self.assertEqual(r4.stderr.strip(), "")

    def test_obs5_structured_logging_example(self):
        example = engines.ROOT / "examples/20_structured_logging.prpl"
        src = example.read_text()
        for mode in [("--vm",), ()]:
            with self.subTest(mode=mode):
                out, err = self.run_source(mode, src, {"PRPL_LOG_LEVEL": "info", "PRPL_OTEL_MODE": "stream"})
                lines = out.splitlines()
                self.assertEqual(lines[-3], "rejected")
                self.assertEqual(lines[-2], "")
                rec = json.loads(lines[-1])
                self.assertEqual(rec["msg"], "order accepted")
                self.assertEqual(rec["order_id"], 42)
                self.assertEqual(rec["token"], "[REDACTED]")
                self.assertEqual(rec["field_level"], "business_tier")
                self.assertIn("trace_id", rec)
                self.assertNotIn("tok_live_secret_99", out + err)

    def test_obs6_http_handler_trace_propagation(self):
        import os, socket, subprocess, urllib.request
        from test_http_admission import free_port
        port = free_port()
        pkg = self.work / "http_obs6"
        pkg.mkdir()
        (pkg / "pkg.toml").write_text('[package]\nname = "http_obs6"\nversion = "0.1.0"\n[capabilities]\nnet = true\n')
        (pkg / "main.prpl").write_text(
            "use `std/http`\n"
            "use `std/log`\n"
            "fn handle(req: any): any {\n"
            "  let line = log.info(`req`, { path: req.path })\n"
            "  return { status: 200, content_type: `application/json`, body: line }\n"
            "}\n"
            f"let _ = http.serve(`127.0.0.1:{port}`, handle, 7)\n"
        )
        bin_path = pkg / "srv"
        b = subprocess.run([str(engines.CLI), "build", str(pkg / "main.prpl"), "-o", str(bin_path)],
                           cwd=pkg, capture_output=True, text=True)
        self.assertEqual(b.returncode, 0, b.stderr + b.stdout)
        env = dict(os.environ, PRPL_OTEL_MODE="stream", PRPL_LOG_LEVEL="info")
        proc = subprocess.Popen([str(bin_path)], cwd=pkg, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            for _ in range(50):
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=0.1):
                        break
                except OSError:
                    time.sleep(0.05)
            # 5 independent requests -> distinct trace_ids
            trace_ids = set()
            for i in range(5):
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/r{i}", timeout=3) as resp:
                    body = json.loads(resp.read().decode())
                    trace_ids.add(body["trace_id"])
            self.assertEqual(len(trace_ids), 5, trace_ids)
            # 6th request: valid traceparent continues parent trace_id
            parent_tid = "0123456789abcdef0123456789abcdef"
            req = urllib.request.Request(
                f"http://127.0.0.1:{port}/parent",
                headers={"traceparent": f"00-{parent_tid}-1122334455667788-01"},
            )
            with urllib.request.urlopen(req, timeout=3) as resp:
                body = json.loads(resp.read().decode())
                self.assertEqual(body["trace_id"], parent_tid)
            # 7th request: invalid traceparent is isolated to a fresh trace_id
            req_bad = urllib.request.Request(
                f"http://127.0.0.1:{port}/bad",
                headers={"traceparent": "not-a-valid-traceparent"},
            )
            with urllib.request.urlopen(req_bad, timeout=3) as resp:
                body = json.loads(resp.read().decode())
                self.assertNotEqual(body["trace_id"], parent_tid)
                self.assertNotIn(body["trace_id"], trace_ids)
        finally:
            proc.communicate(timeout=5)


if __name__ == "__main__":
    unittest.main()
