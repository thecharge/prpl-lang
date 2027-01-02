#!/usr/bin/env python3
"""Fast (<30s) local pre-flight verifier for cross-platform GitHub Actions releases."""

from __future__ import annotations

import ast
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import textwrap
import yaml

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW_PATH = ROOT / ".github" / "workflows" / "cross-release.yml"
TASKFILE_PATH = ROOT / "Taskfile.yml"
SIGN_SCRIPT = ROOT / "scripts" / "sign_platform_receipt.py"
TLS_FIXTURE = ROOT / "assets" / "prpl" / "crates" / "prpl-backend-c11" / "tls_target_https_client.prpl"
RETIRED_RUNNERS = ("macos-14", "macos-13", "ubuntu-20.04")
INLINE_PY_RE = re.compile(r"python3\b[^\n]*<<'PY'\n(.*?)\n[ \t]*PY\b", re.DOTALL)


def local_script_modules() -> set[str]:
    return {p.stem for p in (ROOT / "scripts").glob("*.py")}


def top_level_imports(source: str) -> set[str]:
    tree = ast.parse(source)
    names: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            names.update(alias.name.split(".")[0] for alias in node.names)
        elif isinstance(node, ast.ImportFrom) and node.module:
            names.add(node.module.split(".")[0])
    return names


def check_yaml_and_drift() -> None:
    for path in (TASKFILE_PATH, WORKFLOW_PATH):
        doc = yaml.safe_load(path.read_text(encoding="utf-8"))
        if not isinstance(doc, dict):
            raise RuntimeError(f"{path} did not parse to a YAML mapping")
    proc = subprocess.run(
        [sys.executable, "-B", str(ROOT / "scripts" / "render_package_manifests.py"), "--check"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"manifest drift check failed:\n{proc.stderr or proc.stdout}")
    print("[PASS] YAML syntax (Taskfile.yml, cross-release.yml) + render_package_manifests --check")


def check_inline_python_blocks() -> None:
    wf_text = WORKFLOW_PATH.read_text(encoding="utf-8")
    allowed = set(sys.stdlib_module_names) | local_script_modules()
    blocks = INLINE_PY_RE.findall(wf_text)
    if not blocks:
        raise RuntimeError("expected at least one inline Python block in cross-release.yml")
    for idx, raw in enumerate(blocks, 1):
        code = textwrap.dedent(raw)
        imports = top_level_imports(code)
        third_party = sorted(imports - allowed)
        if third_party:
            raise RuntimeError(f"inline Python block #{idx} has third-party imports: {third_party}")
    print(f"[PASS] AST + stdlib-only check on {len(blocks)} inline Python block(s)")


def resolve_prpl_bin() -> Path:
    candidates = [
        ROOT / "target" / "release" / "prpl",
        ROOT / "target" / "debug" / "prpl",
    ]
    existing = [p for p in candidates if p.is_file()]
    if not existing:
        raise RuntimeError("prpl binary not found in target/release/prpl or target/debug/prpl")
    return max(existing, key=lambda p: p.stat().st_mtime)


def check_sign_script_and_smoke() -> None:
    allowed = set(sys.stdlib_module_names) | local_script_modules()
    imports = top_level_imports(SIGN_SCRIPT.read_text(encoding="utf-8"))
    third_party = sorted(imports - allowed)
    if third_party:
        raise RuntimeError(f"sign_platform_receipt.py has third-party imports: {third_party}")
    imp = subprocess.run(
        [sys.executable, "-B", "-c", "import sys; sys.path.insert(0, 'scripts'); import sign_platform_receipt"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if imp.returncode != 0:
        raise RuntimeError(f"sign_platform_receipt.py import failed:\n{imp.stderr}")

    prpl_bin = resolve_prpl_bin()

    with tempfile.TemporaryDirectory(prefix="prpl_preflight_sign_") as td:
        work = Path(td)
        stage = work / "stage"
        stage.mkdir()
        (stage / "prpl").symlink_to(prpl_bin)
        tag = "v0.0.0-preflight"
        target = "linux-x86_64"
        archive = f"prpl-{tag}-{target}.tar.gz"
        for fname in (
            archive,
            f"prpl-{tag}-{target}.sbom.cdx.json",
            f"prpl-{target}.cbom.cdx.json",
            f"prpl-{target}.evidence.json",
        ):
            (work / fname).write_text('{"ok": true}\n', encoding="utf-8")
        proc = subprocess.run(
            [sys.executable, "-B", str(SIGN_SCRIPT), str(stage), target, tag, "", archive],
            cwd=work,
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"sign_platform_receipt.py smoke failed:\n{proc.stderr or proc.stdout}")
        sig_path = work / f"prpl-{target}.release-v3.sig.json"
        doc = json.loads(sig_path.read_text(encoding="utf-8"))
        auth = doc.get("auth", {})
        if auth.get("mode") != "portable-pqc" or auth.get("algorithm") != "ed25519+mldsa87":
            raise RuntimeError(f"unexpected signature envelope: {auth}")
    print("[PASS] sign_platform_receipt.py stdlib import + live Ed25519+ML-DSA-87 smoke test")


def check_no_zig_tls_build() -> None:
    prpl_bin = resolve_prpl_bin()
    env = dict(os.environ, PATH="/usr/bin:/bin")
    with tempfile.TemporaryDirectory(prefix="prpl_preflight_tls_") as td:
        out_bin = Path(td) / "tls_target_https_client"
        proc = subprocess.run(
            [str(prpl_bin), "build", "--level", "3", str(TLS_FIXTURE), "-o", str(out_bin)],
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0 or not out_bin.is_file():
            raise RuntimeError(f"no-zig TLS build failed ({prpl_bin}):\n{proc.stderr or proc.stdout}")
    print(f"[PASS] PATH=/usr/bin:/bin build of tls_target_https_client.prpl succeeded without zig ({prpl_bin.relative_to(ROOT)})")


def check_no_retired_runners() -> None:
    wf_text = WORKFLOW_PATH.read_text(encoding="utf-8")
    found = [label for label in RETIRED_RUNNERS if label in wf_text]
    if found:
        raise RuntimeError(f"retired runner label(s) present in cross-release.yml: {found}")
    print("[PASS] zero retired runner labels (macos-14, macos-13, ubuntu-20.04)")


def main() -> int:
    checks = (
        check_yaml_and_drift,
        check_inline_python_blocks,
        check_sign_script_and_smoke,
        check_no_zig_tls_build,
        check_no_retired_runners,
    )
    for fn in checks:
        fn()
    print("PREFLIGHT OK: all cross-release checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
