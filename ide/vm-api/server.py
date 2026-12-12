#!/usr/bin/env python3
"""Hardened PRPL Web IDE API server backed by native `prpl` and `prpl lsp` (`Task 9.7`)."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

PRPL_BIN = os.environ.get("PRPL_BIN", "prpl")
MAX_BODY_BYTES = 256 * 1024
CMD_TIMEOUT_SEC = 10


def _safe_rel_path(name: str) -> str:
    cleaned = name.strip().replace("\\", "/")
    if not cleaned or cleaned.startswith("/") or ".." in Path(cleaned).parts:
        raise ValueError(f"unsafe virtual file path: {name!r}")
    return cleaned


def _materialize_workspace(
    tmp: Path, source: str, file_name: str, files: dict[str, object] | None
) -> Path:
    safe_main = _safe_rel_path(file_name or "main.prpl")
    if isinstance(files, dict):
        for raw_name, raw_content in files.items():
            rel = _safe_rel_path(str(raw_name))
            dest = tmp / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(str(raw_content), encoding="utf-8")
    main_path = tmp / safe_main
    main_path.parent.mkdir(parents=True, exist_ok=True)
    main_path.write_text(source, encoding="utf-8")
    return main_path


def run_prpl_command(
    args: list[str],
    source: str,
    *,
    file_name: str = "main.prpl",
    files: dict[str, object] | None = None,
    tail_args: list[str] | None = None,
) -> dict[str, object]:
    with tempfile.TemporaryDirectory(prefix="prpl_ide_") as tmp_str:
        tmp = Path(tmp_str)
        src_path = _materialize_workspace(tmp, source, file_name, files)
        before = {
            p.relative_to(tmp).as_posix(): p.read_bytes()
            for p in tmp.rglob("*")
            if p.is_file()
        }
        cmd = [PRPL_BIN, *args, str(src_path), *(tail_args or [])]
        try:
            proc = subprocess.run(
                cmd,
                cwd=tmp,
                capture_output=True,
                text=True,
                timeout=CMD_TIMEOUT_SEC,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return {
                "exit_code": 124,
                "stdout": "",
                "stderr": f"Command timed out after {CMD_TIMEOUT_SEC}s.",
                "written_files": {},
            }
        written: dict[str, str] = {}
        for p in tmp.rglob("*"):
            if not p.is_file():
                continue
            rel = p.relative_to(tmp).as_posix()
            raw = p.read_bytes()
            if before.get(rel) != raw:
                written[rel] = raw.decode("utf-8", errors="replace")
        return {
            "exit_code": proc.returncode,
            "stdout": proc.stdout,
            "stderr": proc.stderr,
            "written_files": written,
        }


def parse_lsp_frames(data: bytes) -> list[dict[str, object]]:
    out: list[dict[str, object]] = []
    idx = 0
    while idx < len(data):
        sep_crlf = data.find(b"\r\n\r\n", idx)
        sep_lf = data.find(b"\n\n", idx)
        if sep_crlf >= 0 and (sep_lf < 0 or sep_crlf <= sep_lf):
            sep, sep_len = sep_crlf, 4
        elif sep_lf >= 0:
            sep, sep_len = sep_lf, 2
        else:
            break
        header = data[idx:sep].decode("ascii", errors="ignore")
        length = 0
        for line in header.splitlines():
            if line.lower().startswith("content-length:"):
                length = int(line.split(":", 1)[1].strip())
        body_start = sep + sep_len
        body_end = body_start + length
        if length <= 0 or body_end > len(data):
            break
        try:
            out.append(json.loads(data[body_start:body_end].decode("utf-8")))
        except json.JSONDecodeError:
            pass
        idx = body_end
    return out


def run_lsp_request(messages: list[dict[str, object]]) -> dict[str, object]:
    chunks: list[bytes] = []
    for msg in messages:
        raw = json.dumps(msg).encode("utf-8")
        chunks.append(f"Content-Length: {len(raw)}\r\n\r\n".encode("ascii") + raw)
    proc = subprocess.run(
        [PRPL_BIN, "lsp"],
        input=b"".join(chunks),
        capture_output=True,
        timeout=CMD_TIMEOUT_SEC,
        check=False,
    )
    return {
        "exit_code": proc.returncode,
        "raw": proc.stdout.decode("utf-8", errors="replace"),
        "messages": parse_lsp_frames(proc.stdout),
        "stderr": proc.stderr.decode("utf-8", errors="replace"),
    }


def _level_args(data: dict[str, object]) -> list[str]:
    lvl = data.get("level")
    if lvl in (1, 2, 3, "1", "2", "3"):
        return ["--level", str(lvl)]
    return []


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
            self._send_json(
                200,
                {
                    "status": "ok",
                    "engine": "native-prpl",
                    "uid": os.getuid(),
                    "gid": os.getgid(),
                },
            )
            return
        self._send_json(404, {"error": "not found"})

    def do_POST(self) -> None:  # noqa: N802
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            self._send_json(400, {"error": "invalid content-length"})
            return
        if length <= 0 or length > MAX_BODY_BYTES:
            self._send_json(413, {"error": "payload size out of bounds"})
            return
        try:
            data = json.loads(self.rfile.read(length).decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            self._send_json(400, {"error": "invalid json payload"})
            return

        source = str(data.get("source", ""))
        file_name = str(data.get("file_name", "main.prpl"))
        files = data.get("files") if isinstance(data.get("files"), dict) else None

        try:
            if self.path == "/api/run":
                args = ["run"]
                if data.get("vm", True):
                    args.append("--vm")
                args.extend(_level_args(data))
                if data.get("trace"):
                    args.append("--trace")
                fail_stage = str(data.get("fail_stage", "")).strip()
                if fail_stage:
                    args.extend(["--fail-stage", fail_stage])
                cli_args = [str(a) for a in data.get("args", []) if str(a)]
                tail = ["--", *cli_args] if cli_args else []
                self._send_json(
                    200,
                    run_prpl_command(
                        args, source, file_name=file_name, files=files, tail_args=tail
                    ),
                )
            elif self.path == "/api/check":
                args = ["check", "--json", *_level_args(data)]
                self._send_json(
                    200,
                    run_prpl_command(args, source, file_name=file_name, files=files),
                )
            elif self.path == "/api/fmt":
                with tempfile.TemporaryDirectory(prefix="prpl_fmt_") as tmp_str:
                    tmp = Path(tmp_str)
                    p = _materialize_workspace(tmp, source, file_name, files)
                    proc = subprocess.run(
                        [PRPL_BIN, "fmt", "--write", str(p)],
                        cwd=tmp,
                        capture_output=True,
                        text=True,
                        timeout=CMD_TIMEOUT_SEC,
                        check=False,
                    )
                    formatted = p.read_text(encoding="utf-8")
                    self._send_json(
                        200,
                        {
                            "exit_code": proc.returncode,
                            "formatted": formatted,
                            "canonical": formatted == source,
                            "stdout": proc.stdout,
                            "stderr": proc.stderr,
                        },
                    )
            elif self.path == "/api/fix":
                with tempfile.TemporaryDirectory(prefix="prpl_fix_") as tmp_str:
                    tmp = Path(tmp_str)
                    p = _materialize_workspace(tmp, source, file_name, files)
                    proc = subprocess.run(
                        [PRPL_BIN, "fix", *_level_args(data), str(p)],
                        cwd=tmp,
                        capture_output=True,
                        text=True,
                        timeout=CMD_TIMEOUT_SEC,
                        check=False,
                    )
                    patched = p.read_text(encoding="utf-8")
                    self._send_json(
                        200,
                        {
                            "exit_code": proc.returncode,
                            "patched": patched,
                            "changed": patched != source,
                            "stdout": proc.stdout,
                            "stderr": proc.stderr,
                        },
                    )
            elif self.path == "/api/test":
                args = ["test", "--vm", *_level_args(data)]
                tier = str(data.get("tier", "")).strip()
                if tier in ("unit", "integration", "e2e"):
                    args.extend(["--tier", tier])
                if data.get("coverage"):
                    args.append("--coverage")
                self._send_json(
                    200,
                    run_prpl_command(args, source, file_name=file_name, files=files),
                )
            elif self.path == "/api/tool":
                tool = str(data.get("tool", "")).strip()
                if tool not in ("mutate", "shake", "sec", "profile", "ast", "prove"):
                    self._send_json(400, {"error": f"unsupported tool: {tool}"})
                    return
                args = [tool]
                if tool == "ast":
                    args.append("--json")
                elif tool in ("mutate", "shake", "sec", "profile"):
                    args.extend(_level_args(data))
                self._send_json(
                    200,
                    run_prpl_command(args, source, file_name=file_name, files=files),
                )
            elif self.path == "/api/lsp":
                msgs = data.get("messages", [])
                if not isinstance(msgs, list):
                    self._send_json(400, {"error": "messages must be a list"})
                    return
                self._send_json(200, run_lsp_request(msgs))
            else:
                self._send_json(404, {"error": "unknown endpoint"})
        except ValueError as exc:
            self._send_json(400, {"error": str(exc)})


def main() -> None:
    host = os.environ.get("PRPL_IDE_HOST", "127.0.0.1")
    port = int(os.environ.get("PRPL_IDE_PORT", "8081"))
    ThreadingHTTPServer((host, port), IdeHandler).serve_forever()


if __name__ == "__main__":
    main()
