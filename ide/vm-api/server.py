#!/usr/bin/env python3
"""Hardened PRPL Web IDE API server backed by native `prpl` and `prpl lsp` (`Task 9.7`)."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

PRPL_BIN = os.environ.get("PRPL_BIN", "prpl")
MAX_BODY_BYTES = 64 * 1024
CMD_TIMEOUT_SEC = 5


def run_prpl_on_source(args: list[str], source: str) -> dict[str, object]:
    with tempfile.TemporaryDirectory(prefix="prpl_ide_") as tmp:
        src_path = Path(tmp) / "main.prpl"
        src_path.write_text(source, encoding="utf-8")
        proc = subprocess.run(
            [PRPL_BIN, *args, str(src_path)],
            capture_output=True,
            text=True,
            timeout=CMD_TIMEOUT_SEC,
            check=False,
        )
        return {
            "exit_code": proc.returncode,
            "stdout": proc.stdout,
            "stderr": proc.stderr,
        }


def run_lsp_request(messages: list[dict[str, object]]) -> str:
    payload = ""
    for msg in messages:
        raw = json.dumps(msg)
        payload += f"Content-Length: {len(raw.encode('utf-8'))}\r\n\r\n{raw}"
    proc = subprocess.run(
        [PRPL_BIN, "lsp"],
        input=payload,
        capture_output=True,
        text=True,
        timeout=CMD_TIMEOUT_SEC,
        check=False,
    )
    return proc.stdout


class IdeHandler(BaseHTTPRequestHandler):
    def _send_json(self, status: int, body: dict[str, object]) -> None:
        raw = json.dumps(body).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        self.wfile.write(raw)

    def log_message(self, format: str, *args: object) -> None:  # noqa: A002
        return

    def do_GET(self) -> None:  # noqa: N802
        if self.path == "/health":
            self._send_json(200, {"status": "ok", "engine": "native-prpl"})
            return
        self._send_json(404, {"error": "not found"})

    def do_POST(self) -> None:  # noqa: N802
        length = int(self.headers.get("Content-Length", "0"))
        if length <= 0 or length > MAX_BODY_BYTES:
            self._send_json(413, {"error": "payload size out of bounds"})
            return
        data = json.loads(self.rfile.read(length).decode("utf-8"))
        source = str(data.get("source", ""))

        if self.path == "/api/run":
            mode = ["--vm"] if data.get("vm", True) else []
            self._send_json(200, run_prpl_on_source(["run", *mode], source))
        elif self.path == "/api/check":
            self._send_json(200, run_prpl_on_source(["check", "--json"], source))
        elif self.path == "/api/fmt":
            with tempfile.TemporaryDirectory(prefix="prpl_fmt_") as tmp:
                p = Path(tmp) / "main.prpl"
                p.write_text(source, encoding="utf-8")
                proc = subprocess.run(
                    [PRPL_BIN, "fmt", str(p)],
                    capture_output=True,
                    text=True,
                    timeout=CMD_TIMEOUT_SEC,
                    check=False,
                )
                self._send_json(
                    200,
                    {
                        "exit_code": proc.returncode,
                        "formatted": p.read_text(encoding="utf-8"),
                        "stderr": proc.stderr,
                    },
                )
        elif self.path == "/api/lsp":
            msgs = data.get("messages", [])
            self._send_json(200, {"raw": run_lsp_request(msgs)})
        else:
            self._send_json(404, {"error": "unknown endpoint"})


def main() -> None:
    host = os.environ.get("PRPL_IDE_HOST", "127.0.0.1")
    port = int(os.environ.get("PRPL_IDE_PORT", "8081"))
    HTTPServer((host, port), IdeHandler).serve_forever()


if __name__ == "__main__":
    main()
