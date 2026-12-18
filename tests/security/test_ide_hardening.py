#!/usr/bin/env python3
"""Negative security regression tests for Task 14.10 (Docker Web IDE & Proxy)."""

from __future__ import annotations

import importlib.util
import json
import os
import sys
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from http.server import ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def _load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec and spec.loader
    mod = importlib.util.module_from_spec(spec)
    sys.path.insert(0, str(path.parent))
    try:
        spec.loader.exec_module(mod)
    finally:
        sys.path.pop(0)
    return mod


class TestIdeHardening(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.api_mod = _load_module("vm_api_server", ROOT / "ide/vm-api/server.py")
        cls.proxy_mod = _load_module("web_proxy", ROOT / "ide/web/proxy.py")
        prpl_bin = os.environ.get("PRPL_BIN") or str(ROOT / "target/debug/prpl")
        cls.api_mod.PRPL_BIN = prpl_bin

        cls.api_srv = ThreadingHTTPServer(("127.0.0.1", 0), cls.api_mod.IdeHandler)
        cls.api_port = cls.api_srv.server_address[1]
        cls.api_thread = threading.Thread(target=cls.api_srv.serve_forever, daemon=True)
        cls.api_thread.start()

        # Create a site dir AND a sibling prefix-collision dir (`site_secret`)!
        cls.tmp_dir = tempfile.TemporaryDirectory(prefix="prpl_proxy_test_")
        base = Path(cls.tmp_dir.name)
        cls.site_dir = base / "site"
        cls.secret_dir = base / "site_secret"
        cls.site_dir.mkdir()
        cls.secret_dir.mkdir()
        (cls.site_dir / "index.html").write_text("<h1>OK</h1>", encoding="utf-8")
        (cls.secret_dir / "secret.txt").write_text("TOP_SECRET", encoding="utf-8")

        cls.proxy_mod.SITE_ROOT = cls.site_dir.resolve()
        cls.proxy_mod.API_UPSTREAM = f"http://127.0.0.1:{cls.api_port}"
        cls.proxy_srv = ThreadingHTTPServer(("127.0.0.1", 0), cls.proxy_mod.WebProxyHandler)
        cls.proxy_port = cls.proxy_srv.server_address[1]
        cls.proxy_thread = threading.Thread(target=cls.proxy_srv.serve_forever, daemon=True)
        cls.proxy_thread.start()

    @classmethod
    def tearDownClass(cls) -> None:
        cls.api_srv.shutdown()
        cls.api_srv.server_close()
        cls.proxy_srv.shutdown()
        cls.proxy_srv.server_close()
        cls.tmp_dir.cleanup()

    def _post(self, path: str, body: bytes, headers: dict[str, str]) -> tuple[int, str]:
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.api_port}{path}",
            data=body,
            headers=headers,
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=10) as resp:
                return resp.status, resp.read().decode("utf-8")
        except urllib.error.HTTPError as err:
            return err.code, err.read().decode("utf-8")

    def test_csrf_rejects_non_json_and_cross_origin(self) -> None:
        payload = json.dumps({"source": "print(1)\n"}).encode("utf-8")
        # 1. text/plain (simple CORS/CSRF bypass) -> 415
        code, _ = self._post("/api/run", payload, {"Content-Type": "text/plain"})
        self.assertEqual(code, 415)

        # 2. Cross-site Sec-Fetch-Site -> 403
        code, _ = self._post(
            "/api/run",
            payload,
            {"Content-Type": "application/json", "Sec-Fetch-Site": "cross-site"},
        )
        self.assertEqual(code, 403)

        # 3. Cross-origin Origin -> 403
        code, _ = self._post(
            "/api/run",
            payload,
            {"Content-Type": "application/json", "Origin": "https://evil.example"},
        )
        self.assertEqual(code, 403)

    def test_api_run_forces_vm_sandbox_and_blocks_host_fs_and_env(self) -> None:
        os.environ["PRPL_SUPER_SECRET_TEST"] = "leaked-value"
        try:
            src = (
                'let etc = read("/etc/passwd")\n'
                "if etc is IoError {\n"
                '    print("BLOCKED_FS")\n'
                "}\n"
                'let sec = env("PRPL_SUPER_SECRET_TEST") or "BLOCKED_ENV"\n'
                "print(sec)\n"
            )
            payload = json.dumps({"source": src, "vm": False}).encode("utf-8")
            code, raw = self._post(
                "/api/run",
                payload,
                {
                    "Content-Type": "application/json",
                    "Origin": f"http://127.0.0.1:{self.api_port}",
                },
            )
            self.assertEqual(code, 200, raw)
            body = json.loads(raw)
            self.assertEqual(body["exit_code"], 0, body)
            self.assertIn("BLOCKED_FS", body["stdout"])
            self.assertIn("BLOCKED_ENV", body["stdout"])
            self.assertNotIn("root:", body["stdout"])
            self.assertNotIn("leaked-value", body["stdout"])
        finally:
            os.environ.pop("PRPL_SUPER_SECRET_TEST", None)

    def test_symlink_and_traversal_rejected_in_written_files(self) -> None:
        with tempfile.TemporaryDirectory(prefix="prpl_sym_") as d:
            tmp = Path(d)
            (tmp / "link.txt").symlink_to("/etc/passwd")
            (tmp / "ok.txt").write_text("safe", encoding="utf-8")
            written = self.api_mod._collect_written_files(tmp, {})
            self.assertIn("ok.txt", written)
            self.assertNotIn("link.txt", written)

    def test_proxy_blocks_sibling_prefix_traversal_and_sets_csp(self) -> None:
        # Valid file succeeds and carries CSP
        with urllib.request.urlopen(
            f"http://127.0.0.1:{self.proxy_port}/index.html", timeout=5
        ) as resp:
            self.assertEqual(resp.status, 200)
            self.assertIn("default-src 'self'", resp.headers.get("Content-Security-Policy", ""))

        # Sibling prefix traversal `/../site_secret/secret.txt` MUST 404 (not bypass startswith!)
        try:
            urllib.request.urlopen(
                f"http://127.0.0.1:{self.proxy_port}/%2e%2e/site_secret/secret.txt",
                timeout=5,
            )
            self.fail("sibling prefix traversal unexpectedly succeeded!")
        except urllib.error.HTTPError as err:
            self.assertEqual(err.code, 404)


if __name__ == "__main__":
    unittest.main()
