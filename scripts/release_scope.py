"""Own a release process group and remove only resources created for this invocation."""

import json
import os
import resource
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
DELIVERY_SECONDS = 60 * 60
PROMOTION_SECONDS = 120
CLEANUP_RESERVE = 30
LABEL = "io.prpl.release"
KINDS = {"container": ["-f"], "network": [], "volume": [], "image": []}


def remaining(deadline, ceiling):
    if deadline is None:
        return ceiling
    seconds = deadline - time.monotonic()
    if seconds <= 0:
        raise TimeoutError("Release cleanup exhausted the shared deadline")
    return min(ceiling, seconds)


def resources(engine, kind, selector, deadline=None):
    flags = ["-a"] if kind in ("container", "image") else []
    result = subprocess.check_output(
        [engine, kind, "ls", *flags, "-q", "--filter", f"label={selector}"],
        text=True, timeout=remaining(deadline, 30),
    )
    ids = set(result.split())
    if ids and kind == "image" and engine == "docker":
        # A persistent preparation image never belongs to a release, even if retagged.
        cached = subprocess.check_output(
            [engine, "image", "ls", "-a", "-q", "--filter", "label=io.prpl.toolchain"],
            text=True, timeout=remaining(deadline, 30),
        )
        ids.difference_update(cached.split())
    return ids


def clean_engine(engine, selectors, deadline):
    errors = []
    for kind, flags in KINDS.items():
        for selector in selectors:
            try:
                ids = resources(engine, kind, selector, deadline)
                if ids:
                    subprocess.run([engine, kind, "rm", *flags, *sorted(ids)], check=True, timeout=remaining(deadline, 60))
                if ids and resources(engine, kind, selector, deadline):
                    errors.append(f"{engine} retained {kind} for {selector}")
            except TimeoutError as error:
                return [*errors, str(error)]
            except (OSError, subprocess.SubprocessError) as error:
                errors.append(str(error))
    return errors


def cleanup(owner, deadline=None):
    errors = []
    for engine in ("docker", "podman"):
        if shutil.which(engine):
            selectors = [f"{LABEL}={owner}"]
            if engine == "docker":
                selectors.extend(f"com.docker.compose.project=prpl-{name}-{owner}" for name in ("ide", "chaos"))
            errors.extend(clean_engine(engine, selectors, deadline))
    return errors


def session_groups(leader):
    """Include nextest children that create their own process groups."""
    groups = set()
    for entry in Path("/proc").glob("[0-9]*/stat"):
        try:
            fields = entry.read_bytes().rsplit(b") ", 1)[1].split()
            if fields[0] != b"Z" and int(fields[3]) == leader:
                groups.add(int(fields[2]))
        except (FileNotFoundError, ProcessLookupError, PermissionError):
            continue
    return groups


def send_group(pid, signum):
    try:
        os.killpg(pid, signum)
    except ProcessLookupError:
        pass


def terminate_group(child, deadline):
    for group in session_groups(child.pid):
        send_group(group, signal.SIGTERM)
    try:
        child.wait(timeout=max(0, min(10, deadline - time.monotonic())))
    except subprocess.TimeoutExpired:
        pass
    finally:
        for group in session_groups(child.pid) | {child.pid}:
            send_group(group, signal.SIGKILL)
        child.wait()
        while session_groups(child.pid):
            if time.monotonic() >= deadline:
                raise TimeoutError("Nested worker group remained alive during cleanup")
            time.sleep(0.01)


def supervise(command, env, deadline, *, cwd=None, operation="Delivery"):
    interrupted = []
    child = None

    def stop(signum, _frame):
        if not interrupted:
            interrupted.append(signum)
            if child is not None:
                send_group(child.pid, signum)

    is_main = threading.current_thread() is threading.main_thread()
    previous = {sig: signal.signal(sig, stop) for sig in (signal.SIGINT, signal.SIGTERM)} if is_main else {}
    try:
        child = subprocess.Popen(command, env=env, cwd=cwd, start_new_session=True)
        if interrupted:
            send_group(child.pid, interrupted[0])
        while child.poll() is None and not interrupted:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                print(f"{operation} deadline reached. Stopping before publication or further checks.", file=sys.stderr)
                interrupted.append(signal.SIGALRM)
                send_group(child.pid, signal.SIGTERM)
                break
            try:
                child.wait(timeout=min(remaining, 0.25))
            except subprocess.TimeoutExpired:
                continue
        if interrupted:
            terminate_group(child, deadline + CLEANUP_RESERVE / 2)
            return 124 if interrupted[0] == signal.SIGALRM else 128 + interrupted[0]
        return child.returncode
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)


def scratch_parent():
    # Keep an explicit private temporary directory. Otherwise prefer executable tmpfs.
    if os.environ.get("TMPDIR"):
        return None
    ram = Path("/dev/shm")
    if not os.access(ram, os.W_OK | os.X_OK):
        return None
    flags = os.statvfs(ram).f_flag
    if flags & getattr(os, "ST_NOEXEC", 0) or shutil.disk_usage(ram).free < 8 * 1024**3:
        return None
    return ram


def process_counters():
    """Linux accounting for this supervisor and reaped descendants, excluding daemon work."""
    usage = [resource.getrusage(who) for who in (resource.RUSAGE_SELF, resource.RUSAGE_CHILDREN)]
    return dict(block_inputs=sum(row.ru_inblock for row in usage),
                block_outputs=sum(row.ru_oublock for row in usage),
                cpu_ms=int(1000 * sum(row.ru_utime + row.ru_stime for row in usage)))


def run(command, evidence):
    limit = PROMOTION_SECONDS if "--reuse-rehearsal" in command else DELIVERY_SECONDS
    started = time.monotonic()
    before = process_counters()
    owner = uuid.uuid4().hex
    result = 1
    errors = []
    with tempfile.TemporaryDirectory(prefix="prpl-release-", dir=scratch_parent()) as work:
        env = dict(os.environ, PRPL_RELEASE_ID=owner, TMPDIR=work, PRPL_RELEASE_EVIDENCE=str(evidence))
        try:
            result = supervise(command, env, started + limit - CLEANUP_RESERVE)
        finally:
            if (evidence / "containers").exists():
                errors = cleanup(owner, started + limit)
            report = {"owner": owner, "exit": result, "errors": errors, "temporary": work}
    elapsed = time.monotonic() - started
    if elapsed > limit:
        result = 124
    report["resources"] = {name: value - before[name] for name, value in process_counters().items()}
    report.update(exit=result or int(bool(errors)), elapsed_seconds=elapsed, limit_seconds=limit)
    (evidence / "cleanup.json").write_text(json.dumps(report, indent=2) + "\n")
    for error in errors:
        print(error, file=sys.stderr)
    return result or int(bool(errors))


if __name__ == "__main__":
    delivery = ROOT / "target/delivery"
    delivery.mkdir(parents=True, exist_ok=True)
    receipt = Path(tempfile.mkdtemp(prefix="release-evidence.", dir=delivery))
    status = run(["bash", ROOT / "scripts/release_worker.sh", *sys.argv[1:]], receipt)
    if status == 0 and "--dry-run" in sys.argv and (receipt / "candidate.json").is_file():
        sys.path.insert(0, str(ROOT / "scripts"))
        from distribution_reuse import finish
        finish(receipt)
    sys.exit(status)
