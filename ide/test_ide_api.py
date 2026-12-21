#!/usr/bin/env python3
"""E2E verification of hardened Docker Compose Web IDE & native `prpl` + `prpl lsp` (`Task 9.7`)."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import uuid
from http.server import ThreadingHTTPServer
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
        "pids_limit:",
        "mem_limit:",
    ):
        assert required in compose, f"compose.yaml missing hardened directive: {required}"


def post_json(url: str, payload: dict[str, object]) -> dict[str, object]:
    req = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=10) as resp:
        return json.loads(resp.read().decode("utf-8"))


def find_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def test_local_api(prpl_bin: Path) -> None:
    ide_server.PRPL_BIN = str(prpl_bin)

    httpd = ThreadingHTTPServer(("127.0.0.1", 0), ide_server.IdeHandler)
    port = httpd.server_address[1]
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=5) as r:
            health = json.loads(r.read().decode("utf-8"))
            assert health["engine"].startswith("native-prpl"), health

        run_url = f"http://127.0.0.1:{port}/api/run"
        rejected = post_json(run_url, {"source": 'print("old")\n', "vm": True})
        assert rejected["exit_code"] == 3 and "E001" in rejected["stderr"], rejected
        assert rejected["stdout"] == "", rejected
        run_res = post_json(run_url, {"source": "let x = 21 * 2\nprint(`ans={x}`)\n", "vm": True})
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
        assert fmt_res["canonical"] is False, fmt_res
        repeated = post_json(
            f"http://127.0.0.1:{port}/api/fmt",
            {"source": fmt_res["formatted"]},
        )
        assert repeated["exit_code"] == 0 and repeated["canonical"] is True, repeated
        assert repeated["formatted"] == fmt_res["formatted"], repeated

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
    print("Local native prpl/lsp API check passed.")


def _docker_exec(compose_cmd: list[str], service: str, py_code: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [*compose_cmd, "exec", "-T", service, "python3", "-c", py_code],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )


def verify_live_docker_stack(binary_dir: Path) -> None:
    subprocess.run(["python3", "-B", "scripts/build_pages.py", "--check-drift"], cwd=ROOT, check=True)

    port = find_free_port()
    project = "prpl-ide-" + os.environ.get("PRPL_RELEASE_ID", uuid.uuid4().hex)
    env = {
        **os.environ,
        "PRPL_IDE_HOST": "127.0.0.1",
        "PRPL_IDE_BINARY_DIR": str(binary_dir),
        "PRPL_IDE_PORT": str(port),
    }
    compose_cmd = ["docker", "compose", "--env-file", os.devnull, "-p", project, "-f", "ide/compose.yaml"]

    try:
        print(f"Building and starting hardened Docker Compose stack on 127.0.0.1:{port}...")
        subprocess.run(
            [*compose_cmd, "up", "-d", "--build", "--wait"],
            cwd=ROOT,
            env=env,
            check=True,
        )

        with (binary_dir / "prpl").open("rb") as stream:
            expected = hashlib.file_digest(stream, "sha256").hexdigest()
        actual = subprocess.check_output(
            [*compose_cmd, "exec", "-T", "vm-api", "sha256sum", "/usr/local/bin/prpl"],
            cwd=ROOT, env=env, text=True,
        ).split()[0]
        if actual != expected:
            raise ValueError("The live IDE compiler differs from the selected candidate")

        # Wait until /health is reachable through `web` -> `vm-api`
        deadline = time.monotonic() + 20.0
        health = None
        last_err: Exception | None = None
        while time.monotonic() < deadline:
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=2) as r:
                    health = json.loads(r.read().decode("utf-8"))
                    break
            except Exception as exc:  # noqa: BLE001
                last_err = exc
                time.sleep(0.3)
        assert health is not None, f"Timed out waiting for Docker IDE /health: {last_err}"
        assert health["engine"].startswith("native-prpl") and health["uid"] == 10001, health

        # 1. Verify container sandbox invariants on BOTH services
        for svc in ("vm-api", "web"):
            chk = _docker_exec(
                compose_cmd,
                svc,
                (
                    "import os, pathlib\n"
                    "assert os.getuid() == 10001 and os.getgid() == 10001\n"
                    "status = pathlib.Path('/proc/1/status').read_text()\n"
                    "assert 'CapEff:\\t0000000000000000' in status, status\n"
                    "assert 'NoNewPrivs:\\t1' in status, status\n"
                    "try:\n"
                    "    pathlib.Path('/app/should_fail').write_text('x')\n"
                    "    raise SystemExit('rootfs unexpectedly writable')\n"
                    "except OSError:\n"
                    "    pass\n"
                    "print('SANDBOX_OK')\n"
                ),
            )
            assert chk.returncode == 0 and "SANDBOX_OK" in chk.stdout, (
                f"{svc} sandbox check failed: stdout={chk.stdout!r} stderr={chk.stderr!r}"
            )
            print(f"PASS sandbox [{svc}]: uid=10001, CapEff=0, NoNewPrivs=1, read-only rootfs enforced")

        # 2. Verify /tmp is mounted noexec,nosuid on vm-api and outbound internet is blocked
        net_chk = _docker_exec(
            compose_cmd,
            "vm-api",
            (
                "import pathlib, socket\n"
                "mounts = pathlib.Path('/proc/mounts').read_text()\n"
                "tmp_lines = [l for l in mounts.splitlines() if ' /tmp ' in l]\n"
                "assert tmp_lines and 'noexec' in tmp_lines[0] and 'nosuid' in tmp_lines[0], tmp_lines\n"
                "s = socket.socket()\n"
                "s.settimeout(1.5)\n"
                "try:\n"
                "    s.connect(('1.1.1.1', 443))\n"
                "    raise SystemExit('vm-api unexpectedly reached external internet')\n"
                "except OSError:\n"
                "    pass\n"
                "print('NET_AND_TMP_OK')\n"
            ),
        )
        assert net_chk.returncode == 0 and "NET_AND_TMP_OK" in net_chk.stdout, (
            f"vm-api net/tmp check failed: {net_chk.stdout!r} {net_chk.stderr!r}"
        )
        print("PASS sandbox [vm-api]: /tmp is noexec,nosuid and external internet is blocked")

        # 3. Run real 25-step Chromium Playwright browser E2E against the live Docker stack
        pw_env = {**os.environ, "PRPL_IDE_URL": f"http://127.0.0.1:{port}"}
        subprocess.run(
            ["node", "ide/e2e_docker_ide.mjs"],
            cwd=ROOT,
            env=pw_env,
            check=True,
        )
        subprocess.run(
            ["node", "web/test_csv_editor.mjs"], cwd=ROOT, check=True,
            env={**pw_env, "PRPL_CSV_CONTAINER_URL": pw_env["PRPL_IDE_URL"]},
        )
        print("The container passed its sandbox, editor, and typed CSV checks.")
    finally:
        subprocess.run(
            [*compose_cmd, "down", "-v", "--remove-orphans", "--rmi", "local"],
            cwd=ROOT,
            env=env,
            check=True,
        )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--docker", action="store_true", help="Run live Docker Compose + 25-step Playwright E2E")
    parser.add_argument("--candidate", type=Path, help="Verify this compiled PRPL executable")
    args = parser.parse_args()

    verify_compose_hardening()
    candidate = args.candidate
    if candidate is None:
        profile = "release" if args.docker or (ROOT / "target/release/prpl").is_file() else "debug"
        candidate = ROOT / "target" / profile / "prpl"
        if not candidate.is_file():
            options = ["--release"] if profile == "release" else []
            subprocess.run(["cargo", "build", "--locked", *options, "-p", "prpl-cli"], cwd=ROOT, check=True)
    test_local_api(candidate.resolve(strict=True))
    if args.docker:
        with tempfile.TemporaryDirectory(prefix="prpl-ide-build-") as work:
            shutil.copy2(candidate, Path(work) / "prpl")
            verify_live_docker_stack(Path(work))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
