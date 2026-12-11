#!/usr/bin/env python3
"""E2E verification of hardened Docker Compose config and native PRPL Web IDE API (`Task 9.7`)."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import threading
import urllib.request
from http.server import HTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "ide" / "vm-api"))
import server as ide_server  # noqa: E402


def verify_compose_hardening() -> None:
    compose = (ROOT / "ide" / "compose.yaml").read_text(encoding="utf-8")
    for required in (
        'user: "10001:10001"',
        "read_only: true",
        "- ALL",
        "no-new-privileges:true",
        "internal: true",
        "tmpfs:",
    ):
        assert required in compose, f"compose.yaml missing hardened directive: {required}"


def post_json(url: str, payload: dict[str, object]) -> dict[str, object]:
    req = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=5) as resp:
        return json.loads(resp.read().decode("utf-8"))


def main() -> int:
    verify_compose_hardening()
    prpl_bin = ROOT / "target" / "debug" / "prpl"
    if not prpl_bin.exists():
        subprocess.run(["cargo", "build", "-q", "-p", "prpl-cli"], cwd=ROOT, check=True)
    ide_server.PRPL_BIN = str(prpl_bin)

    httpd = HTTPServer(("127.0.0.1", 0), ide_server.IdeHandler)
    port = httpd.server_address[1]
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=5) as r:
            health = json.loads(r.read().decode("utf-8"))
            assert health["engine"] == "native-prpl"

        run_res = post_json(
            f"http://127.0.0.1:{port}/api/run",
            {"source": 'let x = 21 * 2\nprint("ans={x}")\n', "vm": True},
        )
        assert run_res["exit_code"] == 0, run_res
        assert run_res["stdout"] == "ans=42\n", run_res

        chk_res = post_json(
            f"http://127.0.0.1:{port}/api/check",
            {"source": "let x = 1\n"},
        )
        assert chk_res["exit_code"] == 0, chk_res

        fmt_res = post_json(
            f"http://127.0.0.1:{port}/api/fmt",
            {"source": "fn a(x: int): int {\nreturn x + 1\n}\n"},
        )
        assert fmt_res["exit_code"] == 0, fmt_res
        assert "    return x + 1" in str(fmt_res["formatted"]), fmt_res

        lsp_res = post_json(
            f"http://127.0.0.1:{port}/api/lsp",
            {
                "messages": [
                    {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
                    {"jsonrpc": "2.0", "id": 2, "method": "shutdown"},
                    {"jsonrpc": "2.0", "method": "exit"},
                ]
            },
        )
        assert '"prpl-lsp"' in str(lsp_res["raw"]), lsp_res
    finally:
        httpd.shutdown()
    print("Hardened Docker Compose IDE invariants & native prpl/lsp API E2E passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
