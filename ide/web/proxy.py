#!/usr/bin/env python3
"""Hardened static web server + reverse proxy for PRPL Docker Web IDE (`Task 9.7`)."""

from __future__ import annotations

import json
import mimetypes
import os
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote, urlsplit

SITE_ROOT = Path(os.environ.get("PRPL_SITE_DIR", "/srv/site")).resolve()
API_UPSTREAM = os.environ.get("PRPL_API_UPSTREAM", "http://vm-api:8081").rstrip("/")
MAX_PROXY_BODY = 256 * 1024

MIME_MAP = {
    ".html": "text/html; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".mjs": "application/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".wasm": "application/wasm",
    ".svg": "image/svg+xml",
    ".ttf": "font/ttf",
    ".png": "image/png",
}


class WebProxyHandler(BaseHTTPRequestHandler):
    def log_message(self, format: str, *args: object) -> None:  # noqa: A002
        return

    def _add_security_headers(self) -> None:
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("X-Frame-Options", "DENY")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header(
            "Content-Security-Policy",
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self' data:; worker-src 'self' blob:; connect-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'",
        )

    def _send_bytes(self, status: int, content_type: str, body: bytes) -> None:
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self._add_security_headers()
        self.end_headers()
        self.wfile.write(body)

    def _proxy(self, method: str) -> None:
        body: bytes | None = None
        if method == "POST":
            try:
                length = int(self.headers.get("Content-Length", "0"))
            except ValueError:
                self._send_bytes(400, "application/json", b'{"error":"invalid content-length"}')
                return
            if length < 0 or length > MAX_PROXY_BODY:
                self._send_bytes(413, "application/json", b'{"error":"payload too large"}')
                return
            body = self.rfile.read(length) if length > 0 else b""
        url = f"{API_UPSTREAM}{self.path}"
        headers = {}
        for hdr in ("Content-Type", "Origin", "Sec-Fetch-Site"):
            val = self.headers.get(hdr)
            if val:
                headers[hdr] = val
        req = urllib.request.Request(url, data=body, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=15) as resp:
                resp_body = resp.read()
                resp_ctype = resp.headers.get("Content-Type", "application/json")
                self._send_bytes(resp.status, resp_ctype, resp_body)
        except urllib.error.HTTPError as err:
            err_body = err.read()
            self._send_bytes(err.code, "application/json", err_body or b'{"error":"upstream"}')
        except OSError as exc:
            msg = json.dumps({"error": f"vm-api unreachable: {exc}"}).encode("utf-8")
            self._send_bytes(502, "application/json", msg)

    def do_GET(self) -> None:  # noqa: N802
        path = unquote(urlsplit(self.path).path)
        if path == "/health" or path.startswith("/api/"):
            self._proxy("GET")
            return
        if path == "/ide/runtime-config.json":
            cfg = json.dumps({"nativeApi": True, "engine": "native-prpl"}).encode("utf-8")
            self._send_bytes(200, "application/json; charset=utf-8", cfg)
            return

        rel = "/index.html" if path == "/" else path
        if rel.endswith("/"):
            rel += "index.html"
        target = (SITE_ROOT / rel.lstrip("/")).resolve()
        if target.is_dir():
            target = (target / "index.html").resolve()
        if not target.is_relative_to(SITE_ROOT) or not target.is_file():
            self._send_bytes(404, "text/plain; charset=utf-8", b"Not Found")
            return
        ext = target.suffix.lower()
        ctype = MIME_MAP.get(ext) or mimetypes.guess_type(str(target))[0] or "application/octet-stream"
        self._send_bytes(200, ctype, target.read_bytes())

    def do_POST(self) -> None:  # noqa: N802
        path = unquote(urlsplit(self.path).path)
        if path.startswith("/api/"):
            self._proxy("POST")
            return
        self._send_bytes(405, "application/json", b'{"error":"method not allowed"}')


def main() -> None:
    host = os.environ.get("PRPL_WEB_HOST", "0.0.0.0")
    port = int(os.environ.get("PRPL_WEB_PORT", "8080"))
    ThreadingHTTPServer((host, port), WebProxyHandler).serve_forever()


if __name__ == "__main__":
    main()
