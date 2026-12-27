"""Resume one exact release Cargo build. Test observations are never cached here."""

import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import tempfile

import mutation_build as build
import mutation_cargo_cache as cache
import mutation_replay as runner
import release_receipts as receipts


PURPOSE = "cargo-build-restart-v1"
METADATA = ("inventory.json", "binaries.json", "baseline.jsonl", "bundled-tests.jsonl")
TRACE = ("PRPL_TASK_TRACE_ID", "PRPL_TASK_TRACE_DIR", "PRPL_TASK_PARENT", "_")


def identity(work, rows, jobs, deadline, cache_key):
    if build.git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("Cargo build restart requires a clean release candidate")
    head, tree = build.git("rev-parse", "HEAD", "HEAD^{tree}").decode().splitlines()
    env = build.build_env(work, jobs, deadline=deadline)
    for key in TRACE:
        env.pop(key, None)
    return receipts.fingerprint(dict(root=str(build.ROOT.resolve()), work=str(work), head=head, tree=tree,
                                     rows=rows, policy=cache_key, env=env, host=list(os.uname()),
                                     uid=os.getuid(), cpus=sorted(os.sched_getaffinity(0))))


def inventory(work, rows):
    """Keep only files belonging to the two successful final test builds."""
    if receipts.encode(json.loads((work / "inventory.json").read_bytes())) != receipts.encode(rows):
        raise ValueError("Changed Cargo build inventory")
    report = json.loads((work / "binaries.json").read_bytes())
    runner.checked_cases(rows, report)
    packages = build.selected_packages(rows)
    paths = set()
    for key, phase, target in (("baseline", "baseline", "target/baseline"), ("binaries", "bundled-tests", "target")):
        cargo = (work / f"{phase}.jsonl").read_text()
        binaries = build.binaries(cargo, work / "source", work / target, packages)
        tests = [runner.checked_binary(work, item) for item in report[key]]
        if len(tests) != len(binaries) or {t.key: t.path for t in tests} != binaries:
            raise ValueError("Changed Cargo build executables")
        paths.update(binaries.values())
    for pair in cache.companion_pairs(work).values():
        paths.update(pair)
    names = [*METADATA, *sorted(str(path.relative_to(work)) for path in paths)]
    return report, names


def copy_digest(source, destination, deadline):
    """Use private copies even on the same filesystem. Hash the bytes being transferred."""
    if source.is_symlink() or not source.is_file():
        raise ValueError("Expected a regular Cargo build artifact")
    digest = hashlib.sha256()
    destination.parent.mkdir(parents=True, exist_ok=True)
    with source.open("rb") as incoming, destination.open("xb") as outgoing:
        while chunk := incoming.read(2 ** 20):
            build.remaining(deadline, 1200)
            digest.update(chunk)
            outgoing.write(chunk)
    destination.chmod(0o400)
    return digest.hexdigest()


def publish(folder, work, rows, key, deadline):
    _, names = inventory(work, rows)
    # One locked slot. Invalidate the previous receipt before replacing any bytes.
    (folder / "receipt.json").unlink(missing_ok=True)
    for path in folder.glob("*.blob"):
        if re.fullmatch(r"[0-9]+\.blob", path.name):
            path.unlink()
    files = {}
    for number, name in enumerate(names):
        files[name] = copy_digest(work / name, folder / f"{number}.blob", deadline)
    receipts.seal(folder / "receipt.json", PURPOSE, dict(key=key, files=files, order=names))


def restore(folder, work, rows, key, deadline):
    payload = receipts.load(folder / "receipt.json", PURPOSE)
    if payload["key"] != key:
        return None
    names, files = payload["order"], payload["files"]
    # Do not expose a partially authenticated executable or a shared inode to the runner.
    with tempfile.TemporaryDirectory(dir=work.parent, prefix=".cargo-restart-") as temp:
        staged = Path(temp)
        for number, name in enumerate(names):
            if name not in METADATA and not re.fullmatch(r"target/(baseline/)?debug/(deps/)?[\w-]+", name):
                raise ValueError("Unexpected Cargo restart file")
            actual = copy_digest(folder / f"{number}.blob", staged / name, deadline)
            if actual != files[name]:
                raise ValueError("Changed Cargo restart bytes")
        for name in names:
            if name not in METADATA:
                (staged / name).chmod(0o500)
        staged.replace(work)
        try:
            report, expected = inventory(work, rows)
            if names != expected:
                raise ValueError("Incomplete Cargo restart file set")
        except (ValueError, KeyError, TypeError, OSError):
            work.replace(staged)
            work.mkdir(mode=0o700)
            raise
    report["errors"] = {int(number): code for number, code in report["errors"].items()}
    build.copy_sources(work / "source")
    build.remaining(deadline, 1200)
    return report


def lock_slot(folder):
    if folder.resolve() != folder:
        raise ValueError("Linked Cargo build cache")
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = folder.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise ValueError("Unsafe Cargo build cache")
    fd = os.open(folder, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        os.close(fd)
        raise
    return fd


def build_or_restore(work, rows, *, jobs, deadline, cache_key):
    work = Path(work).resolve(strict=True)
    if any(work.iterdir()):
        raise ValueError("Rust bundles require empty private scratch")
    build.remaining(deadline, 1200)
    if not cache_key:
        return build.build(work, rows, jobs=jobs, deadline=deadline)
    key = identity(work, rows, jobs, deadline, cache_key)
    folder = receipts.CACHE / PURPOSE
    try:
        fd = lock_slot(folder)
    except (OSError, ValueError):
        return build.build(work, rows, jobs=jobs, deadline=deadline)
    try:
        return locked_build(folder, work, rows, jobs, deadline, cache_key, key)
    finally:
        os.close(fd)


def locked_build(folder, work, rows, jobs, deadline, cache_key, key):
    try:
        report = restore(folder, work, rows, key, deadline)
    except (OSError, ValueError, TypeError, KeyError, RecursionError, OverflowError):
        if any(work.iterdir()):
            raise
        report = None
    if report is None:
        report = build.build(work, rows, jobs=jobs, deadline=deadline)
        if identity(work, rows, jobs, deadline, cache_key) != key:
            raise ValueError("Changed Cargo build inputs")
        try:
            publish(folder, work, rows, key, deadline)
        except OSError as error:
            print(f"Cargo build restart unavailable: {error}", flush=True)
    else:
        if identity(work, rows, jobs, deadline, cache_key) != key:
            raise ValueError("Changed Cargo restart inputs")
        print("Restored authenticated Cargo build for this candidate", flush=True)
    build.remaining(deadline, 1200)
    return report
