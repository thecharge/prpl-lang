"""Run the same Trust cases against the pinned release and this candidate."""
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import verify_compatibility as compat


class Paired(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.cli = Path(os.environ["PRPL_BIN"]).resolve()
        target = os.environ.get("PRPL_BASELINE_BIN")
        if target:
            cls.previous = Path(target).resolve()
        else:
            temp = tempfile.TemporaryDirectory()
            cls.addClassCleanup(temp.cleanup)
            compat.alpha7_baseline(Path(temp.name))
            cls.previous = Path(temp.name) / "prpl"
        compat.verify_previous_cli(cls.previous, compat.ALPHA7_CLI)
        cls.candidate_hash = compat.sha(cls.cli)
        if os.environ.get("PRPL_COMPILER_SHA256", cls.candidate_hash) != cls.candidate_hash:
            raise ValueError("unexpected compiler for paired runner checks")
        print(f"Released {compat.sha(cls.previous)} candidate {cls.candidate_hash}", flush=True)

    @classmethod
    def tearDownClass(cls):
        compat.verify_previous_cli(cls.previous, compat.ALPHA7_CLI)
        if compat.sha(cls.cli) != cls.candidate_hash:
            raise ValueError("candidate changed during paired checks")

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.env = dict(os.environ, PRPL_NO_CACHE="1", PRPL_OTEL_MODE="off")

    def invoke(self, binary, *args, status=0, limit=60):
        proc = subprocess.Popen([binary, *args], cwd=self.work, env=self.env, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, start_new_session=True, text=True)
        try:
            stdout, stderr = proc.communicate(timeout=limit)
            observed = proc.returncode
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            stdout, stderr = proc.communicate()
            observed = "timeout"
        self.assertEqual(observed, status, (binary, args, stdout, stderr))
        return stdout, stderr
