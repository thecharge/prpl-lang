#!/usr/bin/env python3
"""Ownership-based release cleanup, resource preflight, and fast source checks.

Implements PRPL 20-minute release plan Items 07, 08, and 09:
- Pre-run resource reservation (free bytes, free inodes, /dev/shm, clean.sh --verify)
- Fast source-only preflight checks ahead of expensive dual clean-root package builds
- Ownership-manifest-tracked scratch cleanup across success, failure, cancellation, and timeout
"""

from __future__ import annotations

import argparse
from collections.abc import Callable
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import uuid

ROOT = Path(__file__).resolve().parent.parent

DEFAULT_MIN_FREE_BYTES = 2 * 1024 * 1024 * 1024  # 2 GiB
DEFAULT_MIN_FREE_INODES = 10_000
DEFAULT_MIN_SHM_BYTES = 256 * 1024 * 1024  # 256 MiB
DEFAULT_MAX_DISK_USED_PCT = 95.0

PROTECTED_REL_PATHS: tuple[str, ...] = (
    ".git",
    "target/qualification",
    "target/delivery",
    "dist",
    "VERSION",
    "Cargo.toml",
    "Cargo.lock",
)

SOURCE_ONLY_PREFLIGHT_STEPS: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("sync_version", ("python3", "-B", "scripts/sync_version.py", "--check")),
    ("render_package_manifests", ("python3", "-B", "scripts/render_package_manifests.py", "--check")),
    ("standards_check", ("tooling/standards/run.sh", "tooling/standards/check.py")),
    ("standards_hygiene", ("tooling/standards/run.sh", "tooling/standards/hygiene.py")),
    ("standards_complexity", ("tooling/standards/run.sh", "tooling/standards/complexity.py")),
)


def _utc_now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def _write_json_atomic(path: Path, payload: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".ownership.", suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, indent=2, sort_keys=True)
            handle.write("\n")
        os.replace(tmp_name, path)
    except BaseException:
        Path(tmp_name).unlink(missing_ok=True)
        raise


def _pid_is_alive(pid: int) -> bool:
    if pid <= 0:
        return False
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def _statvfs_metrics(path: Path) -> dict:
    st = os.statvfs(path)
    total_bytes = st.f_frsize * st.f_blocks
    free_bytes = st.f_frsize * st.f_bavail
    used_bytes = max(0, total_bytes - (st.f_frsize * st.f_bfree))
    used_pct = round((used_bytes / total_bytes) * 100.0, 2) if total_bytes > 0 else 100.0
    return {
        "path": str(path),
        "total_bytes": total_bytes,
        "free_bytes": free_bytes,
        "used_pct": used_pct,
        "free_inodes": st.f_favail,
        "total_inodes": st.f_files,
    }


def _paths_overlap(left: Path, right: Path) -> bool:
    return left == right or right in left.parents or left in right.parents


def _manifest_conflict(manifest_file: Path, resolved_target: Path, own_run_id: str | None) -> str | None:
    try:
        data = json.loads(manifest_file.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return f"unreadable ownership manifest: {manifest_file}"
    if not isinstance(data, dict):
        return f"malformed ownership manifest: {manifest_file}"
    run_id = str(data.get("run_id") or "")
    if (own_run_id and run_id == own_run_id) or data.get("status") != "active":
        return None
    owner_pid = data.get("owner_pid")
    if not isinstance(owner_pid, int) or not _pid_is_alive(owner_pid):
        return None
    claimed = [data.get("scratch_dir", ""), *(data.get("owned_paths") or [])]
    for raw in claimed:
        if raw and _paths_overlap(Path(str(raw)).resolve(), resolved_target):
            return f"path '{resolved_target}' is actively owned by run '{run_id}' (pid {owner_pid})"
    return None


def _find_conflicting_owner(manifests_dir: Path, target_path: Path, own_run_id: str | None = None) -> str | None:
    if not manifests_dir.is_dir():
        return None
    resolved_target = target_path.resolve()
    for manifest_file in sorted(manifests_dir.glob("*.ownership.json")):
        conflict = _manifest_conflict(manifest_file, resolved_target, own_run_id)
        if conflict:
            return conflict
    return None


def _run_clean_verify(root: Path, runner: Callable[..., object] | None) -> tuple[bool, str | None]:
    clean_script = root / "scripts" / "clean.sh"
    if not clean_script.is_file():
        return True, None
    cmd = ["bash", str(clean_script), "--verify"]
    if runner is not None:
        try:
            runner(cmd)
            return True, None
        except (SystemExit, subprocess.CalledProcessError) as exc:
            return False, f"scripts/clean.sh --verify failed: {exc}"
    proc = subprocess.run(cmd, cwd=root, capture_output=True, text=True)
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip() or f"exit {proc.returncode}"
        return False, f"scripts/clean.sh --verify failed: {detail}"
    return True, None


def preflight_resources(
    root: Path = ROOT,
    *,
    shm_path: Path = Path("/dev/shm"),
    min_free_bytes: int = DEFAULT_MIN_FREE_BYTES,
    min_free_inodes: int = DEFAULT_MIN_FREE_INODES,
    min_shm_bytes: int = DEFAULT_MIN_SHM_BYTES,
    max_disk_used_pct: float = DEFAULT_MAX_DISK_USED_PCT,
    run_clean_verify: bool = True,
    active_manifests_dir: Path | None = None,
    candidate_scratch_dir: Path | None = None,
    runner: Callable[..., object] | None = None,
    strict: bool = True,
) -> dict:
    """Verify disk, inode, /dev/shm capacity, ownership certainty, and workspace hygiene."""
    errors: list[str] = []
    disk = _statvfs_metrics(root)
    if disk["free_bytes"] < min_free_bytes:
        errors.append(f"insufficient disk space on {root}: {disk['free_bytes']} < {min_free_bytes} bytes")
    if disk["free_inodes"] < min_free_inodes:
        errors.append(f"insufficient free inodes on {root}: {disk['free_inodes']} < {min_free_inodes}")
    if disk["used_pct"] >= max_disk_used_pct:
        errors.append(f"filesystem usage too high on {root}: {disk['used_pct']}% >= {max_disk_used_pct}%")

    shm: dict | None = None
    if shm_path.exists():
        shm = _statvfs_metrics(shm_path)
        if shm["free_bytes"] < min_shm_bytes:
            errors.append(f"insufficient /dev/shm space on {shm_path}: {shm['free_bytes']} < {min_shm_bytes} bytes")
    else:
        errors.append(f"shared memory mount unavailable: {shm_path}")

    if active_manifests_dir is not None and candidate_scratch_dir is not None:
        conflict = _find_conflicting_owner(active_manifests_dir, candidate_scratch_dir)
        if conflict:
            errors.append(f"uncertain ownership: {conflict}")

    clean_verify_passed = True
    if run_clean_verify:
        clean_verify_passed, clean_err = _run_clean_verify(root, runner)
        if clean_err:
            errors.append(clean_err)

    inventory = {
        "checked_at_utc": _utc_now(),
        "root": str(root),
        "disk": disk,
        "shm": shm,
        "clean_verify_passed": clean_verify_passed,
        "ok": not errors,
        "errors": errors,
    }
    if strict and errors:
        detail = "\n  - ".join(errors)
        raise SystemExit(f"Release preflight resource reservation failed:\n  - {detail}")
    return inventory


def run_source_preflight(root: Path = ROOT, runner: Callable[..., object] | None = None) -> dict:
    """Run fast source-only checks ahead of expensive dual clean-root package builds."""
    started = time.monotonic()
    timings: dict[str, float] = {}

    t0 = time.monotonic()
    import yaml

    taskfile = root / "Taskfile.yml"
    doc = yaml.safe_load(taskfile.read_text(encoding="utf-8"))
    if not isinstance(doc, dict) or not isinstance(doc.get("tasks"), dict):
        raise SystemExit(f"Source preflight failed: invalid Taskfile.yml structure at {taskfile}")
    timings["taskfile_yaml_parse"] = round(time.monotonic() - t0, 4)

    for step_name, cmd in SOURCE_ONLY_PREFLIGHT_STEPS:
        step_start = time.monotonic()
        if runner is not None:
            runner(list(cmd))
        else:
            proc = subprocess.run(list(cmd), cwd=root, capture_output=True, text=True)
            if proc.returncode != 0:
                detail = (proc.stderr or proc.stdout).strip() or f"exit {proc.returncode}"
                raise SystemExit(f"Source preflight step '{step_name}' failed: {detail}")
        timings[step_name] = round(time.monotonic() - step_start, 4)

    return {
        "status": "passed",
        "steps_s": timings,
        "total_seconds": round(time.monotonic() - started, 4),
    }


def _is_protected_path(candidate: Path, root: Path) -> bool:
    resolved = candidate.resolve()
    root_resolved = root.resolve()
    if resolved == root_resolved or resolved in root_resolved.parents:
        return True
    for rel in PROTECTED_REL_PATHS:
        protected = (root_resolved / rel).resolve()
        if resolved == protected or protected in resolved.parents or resolved in protected.parents:
            return True
    return False


def _send_signal(pid: int, sig: int) -> str:
    """Return 'sent', 'gone', or 'denied'."""
    own_pgid = os.getpgrp() if hasattr(os, "getpgrp") else None
    try:
        if os.name == "posix" and hasattr(os, "getpgid"):
            pgid = os.getpgid(pid)
            if pgid != own_pgid:
                os.killpg(pgid, sig)
                return "sent"
        os.kill(pid, sig)
        return "sent"
    except ProcessLookupError:
        return "gone"
    except PermissionError:
        return "denied"


def _stop_pid(pid: int, wait_s: float = 0.5) -> bool:
    if not _pid_is_alive(pid):
        return True
    status = _send_signal(pid, signal.SIGTERM)
    if status != "sent":
        return status == "gone"

    deadline = time.monotonic() + wait_s
    while time.monotonic() < deadline:
        try:
            if os.waitpid(pid, os.WNOHANG)[0] == pid:
                return True
        except ChildProcessError:
            pass
        if not _pid_is_alive(pid):
            return True
        time.sleep(0.02)

    kill_status = _send_signal(pid, signal.SIGKILL)
    if kill_status != "sent":
        return kill_status == "gone"
    try:
        os.waitpid(pid, 0)
    except ChildProcessError:
        pass
    return not _pid_is_alive(pid)


class ReleaseRunOwnership:
    """Tracks owned scratch paths and child PIDs for deterministic, sentinel-safe cleanup."""

    def __init__(
        self,
        root: Path = ROOT,
        *,
        run_id: str | None = None,
        scratch_root: Path | None = None,
        manifests_dir: Path | None = None,
    ) -> None:
        self.root = root.resolve()
        ts = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        self.run_id = run_id or f"prpl-rel-{ts}-{os.getpid()}-{uuid.uuid4().hex[:8]}"
        self.scratch_root = (scratch_root or (self.root / "target" / "release-runs")).resolve()
        self.manifests_dir = (manifests_dir or self.scratch_root).resolve()
        self.scratch_dir = (self.scratch_root / self.run_id).resolve()
        self.manifest_path = self.manifests_dir / f"{self.run_id}.ownership.json"
        self.owned_paths: list[str] = []
        self.owned_pids: list[int] = []
        self.created_at_utc = _utc_now()
        self.status = "active"
        self._cleaned = False

        conflict = _find_conflicting_owner(self.manifests_dir, self.scratch_dir, own_run_id=self.run_id)
        if conflict:
            raise SystemExit(f"Refusing to start release run '{self.run_id}': {conflict}")
        self.scratch_dir.mkdir(parents=True, exist_ok=True)
        os.chmod(self.scratch_dir, 0o700)
        self.owned_paths.append(str(self.scratch_dir))
        self._persist_manifest()

    def _persist_manifest(self) -> None:
        payload = {
            "run_id": self.run_id,
            "owner_pid": os.getpid(),
            "created_at_utc": self.created_at_utc,
            "updated_at_utc": _utc_now(),
            "status": self.status,
            "scratch_dir": str(self.scratch_dir),
            "owned_paths": list(self.owned_paths),
            "owned_pids": list(self.owned_pids),
        }
        _write_json_atomic(self.manifest_path, payload)

    def register_path(self, path: Path | str) -> Path:
        resolved = Path(path).resolve()
        if _is_protected_path(resolved, self.root):
            raise ValueError(f"Refusing to register protected path as owned scratch: {resolved}")
        conflict = _find_conflicting_owner(self.manifests_dir, resolved, own_run_id=self.run_id)
        if conflict:
            raise ValueError(f"Refusing to claim path owned by another run: {conflict}")
        key = str(resolved)
        if key not in self.owned_paths:
            self.owned_paths.append(key)
            self._persist_manifest()
        return resolved

    def create_scratch_subdir(self, name: str) -> Path:
        subdir = (self.scratch_dir / name).resolve()
        if self.scratch_dir not in subdir.parents:
            raise ValueError(f"Scratch subdir '{name}' escapes run scratch directory")
        subdir.mkdir(parents=True, exist_ok=True)
        return self.register_path(subdir)

    def register_pid(self, pid: int) -> None:
        if pid <= 0 or pid == os.getpid():
            raise ValueError(f"Invalid owned child pid: {pid}")
        if pid not in self.owned_pids:
            self.owned_pids.append(pid)
            self._persist_manifest()

    def _remove_owned_paths(self, ordered: list[Path]) -> tuple[int, list[str]]:
        removed = 0
        errors: list[str] = []
        for path in ordered:
            if _is_protected_path(path, self.root):
                errors.append(f"refused to delete protected path: {path}")
                continue
            if not path.exists() and not path.is_symlink():
                continue
            try:
                if path.is_symlink() or path.is_file():
                    path.unlink()
                elif path.is_dir():
                    shutil.rmtree(path)
                removed += 1
            except OSError as exc:
                errors.append(f"failed to remove {path}: {exc}")
        return removed, errors

    def cleanup(self, outcome: str = "success", *, remove_manifest: bool = True) -> dict:
        """Stop owned PIDs and remove ONLY manifest-listed paths; never touch unrelated files."""
        before_free = _statvfs_metrics(self.root)["free_bytes"]
        surviving_pids = [pid for pid in self.owned_pids if not _stop_pid(pid)]
        ordered = sorted((Path(p) for p in self.owned_paths), key=lambda p: len(p.parts), reverse=True)
        removed, errors = self._remove_owned_paths(ordered)
        leftovers = [str(p) for p in ordered if p.exists() or p.is_symlink()]
        after_free = _statvfs_metrics(self.root)["free_bytes"]
        clean_ok = not leftovers and not surviving_pids and not errors
        self.status = "cleaned" if clean_ok else "incomplete"
        self._cleaned = True

        if remove_manifest and clean_ok:
            self.manifest_path.unlink(missing_ok=True)
        else:
            self._persist_manifest()

        return {
            "run_id": self.run_id,
            "outcome": outcome,
            "status": "clean" if clean_ok else "incomplete",
            "owned_paths_removed": removed,
            "owned_leftovers": len(leftovers),
            "leftover_paths": leftovers,
            "surviving_pids": surviving_pids,
            "disk_before_free_bytes": before_free,
            "disk_after_free_bytes": after_free,
            "disk_delta_bytes": after_free - before_free,
            "errors": errors,
        }


def _parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--preflight", action="store_true", help="Run pre-run resource reservation checks.")
    group.add_argument("--source-preflight", action="store_true", help="Run fast source-only checks ahead of packaging.")
    group.add_argument("--verify", action="store_true", help="Verify workspace resources and absence of owned leftovers.")
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = _parse_args(argv)
    if args.preflight or args.verify:
        inventory = preflight_resources(ROOT, strict=True)
        print(json.dumps(inventory, indent=2, sort_keys=True))
        return 0
    report = run_source_preflight(ROOT)
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
