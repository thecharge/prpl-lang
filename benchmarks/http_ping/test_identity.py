"""Check which inputs a benchmark receipt can certify."""

import json
import tempfile
import unittest
from contextlib import ExitStack
from pathlib import Path
from unittest.mock import patch

import run


class ReceiptTests(unittest.TestCase):
    def replay(self, directory, changed):
        root = Path(directory)
        # The independent verifier checks the full inventory. This test changes real bytes
        # at each boundary, using the same digest functions as the recorder.
        lock = root / "Cargo.lock"
        compiler = root / "prpl"
        server = root / "prpl-ping"
        for path in (lock, compiler, server):
            path.write_bytes(b"original")

        def identity(prpl, source):
            return {"compiler": run.sha(prpl), "sources": {"Cargo.lock": run.sha(lock)}}

        def build(prpl):
            if changed == "during build":
                lock.write_bytes(b"new")

        def trial(*args, **kwargs):
            if changed == "source":
                lock.write_bytes(b"new")
            if changed == "binary":
                server.write_bytes(b"new")
            return {"verified": 1}

        with ExitStack() as stack:
            for name, value in {
                "OUT": root,
                "source_identity": identity,
                "build": build,
                "trial": trial,
                "metadata": lambda *args: {"server": run.sha(server)},
                "summarize": lambda _: {},
            }.items():
                stack.enter_context(patch.object(run, name, value))
            stack.enter_context(patch.object(run.sp, "run"))
            stack.enter_context(patch("sys.argv", ["run.py", "--prpl", str(compiler)]))
            if changed:
                with self.assertRaisesRegex(ValueError, "inputs changed"):
                    run.main()
                self.assertFalse((root / "report.json").exists())
            else:
                run.main()
                report = json.loads((root / "report.json").read_text())
                self.assertEqual(len(report["runs"]), 40)
                self.assertEqual(report["metadata"]["server"], run.sha(server))

    def test_receipt_requires_stable_build_sources_and_binaries(self):
        for changed in ("during build", "source", "binary", None):
            with self.subTest(changed=changed), tempfile.TemporaryDirectory() as directory:
                self.replay(directory, changed)


if __name__ == "__main__":
    unittest.main()
