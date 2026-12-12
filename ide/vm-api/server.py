#!/usr/bin/env python3
"""Hardened PRPL Web IDE API server backed by sandboxed `prpl --vm` and `prpl lsp` (`Task 9.7`, `Task 14.10`)."""

from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

PRPL_BIN = os.environ.get("PRPL_BIN", "prpl")
MAX_BODY_BYTES = 256 * 1024
MAX_WRITTEN_FILE_BYTES = 128 * 1024
MAX_WRITTEN_TOTAL_BYTES = 512 * 1024
MAX_WRITTEN_FILES = 32
CMD_TIMEOUT_SEC = 10
SOCKET_TIMEOUT_SEC = 15.0
MAX_CONCURRENT_WORKERS = int(os.environ.get("PRPL_IDE_MAX_WORKERS", "4"))
WORKER_SEMAPHORE = threading.BoundedSemaphore(MAX_CONCURRENT_WORKERS)
SAFE_STAGE_RE = re.compile(r"^[A-Za-z0-9_.-]{1,64}$")
ALLOWED_ORIGIN_HOSTS = {
    h.strip().lower()
    for h in os.environ.get(
        "PRPL_IDE_ALLOWED_ORIGINS", "127.0.0.1,localhost"
    ).split(",")
    if h.strip()
}


def _sandbox_env() -> dict[str, str]:
    """Build a minimal scrubbed environment blocking host secret exfiltration."""
    return {
        "PATH": os.environ.get("PATH", "/usr/local/bin:/usr/bin:/bin"),
        "PRPL_VM_SANDBOX": "1",
        "LANG": "C.UTF-8",
    }


def _safe_rel_path(name: str) -> str:
    cleaned = name.strip().replace("\\", "/")
    if (
        not cleaned
        or cleaned.startswith("/")
        or cleaned.startswith("-")
        or "\x00" in cleaned
        or ".." in Path(cleaned).parts
    ):
        raise ValueError(f"unsafe virtual file path: {name!r}")
    return cleaned


def _ensure_confined(root: Path, dest: Path) -> None:
    root_resolved = root.resolve()
    cur = root_resolved
    for part in dest.relative_to(root).parts:
        cur = cur / part
        if cur.is_symlink():
            raise ValueError(f"symlinks are forbidden in virtual workspace: {part!r}")
    resolved = dest.resolve(strict=False)
    if not resolved.is_relative_to(root_resolved):
        raise ValueError(f"path escapes virtual workspace: {dest.name!r}")


def _materialize_workspace(
    tmp: Path, source: str, file_name: str, files: dict[str, object] | None
) -> Path:
    safe_main = _safe_rel_path(file_name or "main.prpl")
    if isinstance(files, dict):
        if len(files) > MAX_WRITTEN_FILES:
            raise ValueError("too many virtual files")
        for raw_name, raw_content in files.items():
            rel = _safe_rel_path(str(raw_name))
            dest = tmp / rel
            _ensure_confined(tmp, dest)
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_text(str(raw_content), encoding="utf-8")
    main_path = tmp / safe_main
    _ensure_confined(tmp, main_path)
    main_path.parent.mkdir(parents=True, exist_ok=True)
    main_path.write_text(source, encoding="utf-8")
    return main_path


def _collect_written_files(tmp: Path, before: dict[str, bytes]) -> dict[str, str]:
    root_resolved = tmp.resolve()
    written: dict[str, str] = {}
    total_bytes = 0
    for p in sorted(tmp.rglob("*")):
        if p.is_symlink() or not p.is_file():
            continue
        if not p.resolve().is_relative_to(root_resolved):
            continue
        rel = p.relative_to(tmp).as_posix()
        size = p.stat().st_size
        if size > MAX_WRITTEN_FILE_BYTES:
            continue
        raw = p.read_bytes()
        if before.get(rel) != raw:
            if len(written) >= MAX_WRITTEN_FILES or total_bytes + len(raw) > MAX_WRITTEN_TOTAL_BYTES:
                break
            total_bytes += len(raw)
            written[rel] = raw.decode("utf-8", errors="replace")
    return written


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
        os.chmod(tmp, 0o700)
        src_path = _materialize_workspace(tmp, source, file_name, files)
        before = {
            p.relative_to(tmp).as_posix(): p.read_bytes()
            for p in tmp.rglob("*")
            if p.is_file() and not p.is_symlink()
        }
        cmd = [PRPL_BIN, *args, str(src_path), *(tail_args or [])]
        try:
            proc = subprocess.run(
                cmd,
                cwd=tmp,
                env=_sandbox_env(),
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
        return {
            "exit_code": proc.returncode,
            "stdout": proc.stdout,
            "stderr": proc.stderr,
            "written_files": _collect_written_files(tmp, before),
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
    try:
        proc = subprocess.run(
            [PRPL_BIN, "lsp"],
            input=b"".join(chunks),
            env=_sandbox_env(),
            capture_output=True,
            timeout=CMD_TIMEOUT_SEC,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return {
            "exit_code": 124,
            "raw": "",
            "messages": [],
            "stderr": f"LSP timed out after {CMD_TIMEOUT_SEC}s.",
        }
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


def check_csrf_headers(headers: dict[str, str] | object) -> tuple[int, str] | None:
    """Validate Content-Type, Sec-Fetch-Site, and Origin anti-CSRF headers."""
    get = headers.get  # type: ignore[attr-defined]
    ctype = (get("Content-Type") or "").split(";", 1)[0].strip().lower()
    if ctype != "application/json":
        return (415, "Content-Type must be application/json")
    sfs = (get("Sec-Fetch-Site") or "").strip().lower()
    if sfs and sfs not in ("same-origin", "none"):
        return (403, f"cross-site request rejected ({sfs})")
    origin = (get("Origin") or "").strip()
    if origin:
        parsed = urlsplit(origin)
        host = (parsed.hostname or "").lower()
        req_host = (get("Host") or "").split(":", 1)[0].strip().lower()
        if parsed.scheme not in ("http", "https") or (
            host not in ALLOWED_ORIGIN_HOSTS and (not req_host or host != req_host)
        ):
            return (403, f"cross-origin request rejected ({origin})")
    return None


class IdeHandler(BaseHTTPRequestHandler):
    def setup(self) -> None:
        super().setup()
        self.request.settimeout(SOCKET_TIMEOUT_SEC)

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
                    "engine": "native-prpl-vm-sandbox",
                    "uid": os.getuid(),
                    "gid": os.getgid(),
                },
            )
            return
        self._send_json(404, {"error": "not found"})

    def do_POST(self) -> None:  # noqa: N802
        csrf_err = check_csrf_headers(self.headers)
        if csrf_err is not None:
            self._send_json(csrf_err[0], {"error": csrf_err[1]})
            return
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
        if not isinstance(data, dict):
            self._send_json(400, {"error": "json payload must be an object"})
            return

        if not WORKER_SEMAPHORE.acquire(timeout=2.0):
            self._send_json(429, {"error": "server busy; retry shortly"})
            return
        try:
            self._handle_post_body(data)
        except ValueError as exc:
            self._send_json(400, {"error": str(exc)})
        finally:
            WORKER_SEMAPHORE.release()

    def _handle_post_body(self, data: dict[str, object]) -> None:
        source = str(data.get("source", ""))
        file_name = str(data.get("file_name", "main.prpl"))
        files = data.get("files") if isinstance(data.get("files"), dict) else None

        if self.path == "/api/run":
            # Always force sandboxed VM execution; ignore any client attempt to disable `--vm`.
            args = ["run", "--vm", "--sandbox", *_level_args(data)]
            if data.get("trace"):
                args.append("--trace")
            fail_stage = str(data.get("fail_stage", "")).strip()
            if fail_stage:
                if not SAFE_STAGE_RE.match(fail_stage):
                    raise ValueError("invalid fail_stage name")
                args.extend(["--fail-stage", fail_stage])
            cli_args = [str(a) for a in data.get("args", []) if str(a)][:32]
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
                os.chmod(tmp, 0o700)
                p = _materialize_workspace(tmp, source, file_name, files)
                proc = subprocess.run(
                    [PRPL_BIN, "fmt", "--write", str(p)],
                    cwd=tmp,
                    env=_sandbox_env(),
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
                os.chmod(tmp, 0o700)
                p = _materialize_workspace(tmp, source, file_name, files)
                proc = subprocess.run(
                    [PRPL_BIN, "fix", *_level_args(data), str(p)],
                    cwd=tmp,
                    env=_sandbox_env(),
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


def main() -> None:
    host = os.environ.get("PRPL_IDE_HOST", "127.0.0.1")
    port = int(os.environ.get("PRPL_IDE_PORT", "8081"))
    ThreadingHTTPServer((host, port), IdeHandler).serve_forever()


if __name__ == "__main__":
    main()
