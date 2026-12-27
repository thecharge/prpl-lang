"""Content-addressed, HMAC-authenticated incremental stage receipt cache."""

import argparse
import fcntl
import json
import re
import shutil
import os
from pathlib import Path
import subprocess
import sys
import time

import stage_inputs
from release_stages import export_span
from release_scope import process_counters
from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal

SKIP_DIRS = {".git", "target", "node_modules", "__pycache__", ".stryker-tmp", ".venv", "dist"}


def collect_inputs(paths):
    inventory = {}
    for raw in paths:
        target = ROOT / raw
        if target.is_symlink():
            raise ValueError(f"Undeclared input link: {target}")
        target = target.resolve()
        if not target.exists():
            inventory[str(raw)] = None
            continue
        if target.is_file():
            rel = str(target.relative_to(ROOT)) if target.is_relative_to(ROOT) else str(target)
            inventory[rel] = digest(target)
            continue
        for dirpath, dirnames, filenames in os.walk(target):
            dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
            if any((Path(dirpath) / d).is_symlink() for d in dirnames):
                raise ValueError(f"Undeclared directory link in {dirpath}")
            for name in sorted(filenames):
                full = Path(dirpath) / name
                if full.is_symlink():
                    raise ValueError(f"Undeclared input link: {full}")
                if not full.is_file():
                    continue
                rel = str(full.relative_to(ROOT)) if full.is_relative_to(ROOT) else str(full)
                inventory[rel] = digest(full)
    return inventory


def normalize_command(command, compiler=None):
    items = list(command)
    if not compiler:
        return items
    raw = str(compiler)
    resolved = str(Path(compiler).resolve())
    names = {raw: "<COMPILER>", resolved: "<COMPILER>",
             f"PRPL_BIN={raw}": "PRPL_BIN=<COMPILER>", f"PRPL_BIN={resolved}": "PRPL_BIN=<COMPILER>"}
    return [names.get(arg, arg) for arg in items]


def qualified(stage):
    return stage in stage_inputs.DOMAINS or stage in stage_inputs.FULL


def stage_key(stage, inputs, command, compiler=None, outputs=()):
    binary = shutil.which(command[0])
    if not binary:
        raise ValueError(f"Missing command {command[0]}")
    manifest = {
        "format": 2,
        "stage": stage,
        "outputs": list(map(str, outputs)),
        "executable": digest(Path(binary).resolve(strict=True)),
        "context": stage_inputs.runtime(stage, compiler) if qualified(stage) else stage_inputs.environment(compiler),
        "inputs": collect_inputs(inputs),
        "command": normalize_command(command, compiler),
        "compiler": digest(Path(compiler).resolve()) if compiler else None,
    }
    return fingerprint(manifest), len(manifest["inputs"])


def receipt_path(stage, key):
    return CACHE / "stage-cache" / stage / f"{key}.json"


def products(outputs):
    return {str(name): digest(ROOT / name) for name in outputs}


def try_reuse(stage, key, outputs=()):
    path = receipt_path(stage, key)
    if not path.is_file():
        return None
    try:
        payload = load(path, f"stage-cache:{stage}")
    except Exception:
        return None
    if payload.get("key") != key or payload.get("stage") != stage:
        return None
    try:
        if payload.get("outputs") != products(outputs) or payload.get("exit") != 0:
            return None
    except (OSError, ValueError):
        return None
    return payload


def check_id(folder, stage):
    """Keep the reusable computation key separate from each required occurrence."""
    if folder and (Path(folder) / "distribution.json").exists():
        report = json.loads((Path(folder) / "distribution.json").read_bytes())
        active = report["stages"][-1]
        if "exit" in active or not active["stage"].startswith("dist."):
            raise ValueError("No active distribution stage for release check")
        return "check." + active["stage"].removeprefix("dist.") + "." + stage, report["owner"]
    return stage, None


def log_result(payload, reused, started):
    folder = os.environ.get("PRPL_RELEASE_EVIDENCE")
    name, owner = check_id(folder, payload["stage"])
    counters = process_counters()
    if folder or os.environ.get("PRPL_TASK_TRACE_DIR"):
        elapsed = time.monotonic_ns() - started
        export_span(name if name.startswith("check.") else "check." + name, time.time_ns() - elapsed, elapsed, payload["exit"],
                    dict(reused=reused, original_seconds=payload.get("seconds", 0), **counters))
    if folder:
        entry = dict(payload, stage=name, owner=owner, reused=reused, resources=counters, elapsed_ns=time.monotonic_ns() - started)
        with (Path(folder) / "checks.jsonl").open("a") as stream:
            stream.write(json.dumps(entry, sort_keys=True) + "\n")


def run_cached(stage, inputs, command, compiler=None, no_cache=False, outputs=()):
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_-]*", stage):
        raise ValueError("Invalid stage name")
    start = time.monotonic_ns()
    if os.environ.get("PRPL_RELEASE_ID") and not qualified(stage):
        status = subprocess.run(command, cwd=ROOT).returncode
        log_result(dict(stage=stage, exit=status), False, start)
        return status
    directory = CACHE / "stage-cache" / stage
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    with (directory / ".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        key, count = stage_key(stage, inputs, command, compiler, outputs)
        hit = None if no_cache else try_reuse(stage, key, outputs)
        if hit is not None:
            log_result(hit, True, start)
            print(f"[stage-cache HIT] {stage} ({key[:12]}, {count} inputs, original {hit['seconds']:.1f}s)", flush=True)
            return 0
        path = receipt_path(stage, key)
        path.unlink(missing_ok=True)
        started = time.monotonic()
        result = subprocess.run(command, cwd=ROOT)
        if result.returncode:
            log_result(dict(stage=stage, exit=result.returncode), False, start)
            return result.returncode
        elapsed = time.monotonic() - started
        if stage_key(stage, inputs, command, compiler, outputs)[0] != key:
            log_result(dict(stage=stage, exit=1), False, start)
            print(f"[stage-cache FAIL] {stage}: inputs changed during execution", file=sys.stderr)
            return 1
        payload = dict(key=key, stage=stage, inputs_count=count, seconds=elapsed,
                       outputs=products(outputs), exit=0, completed_ns=time.time_ns())
        seal(path, f"stage-cache:{stage}", payload)
        log_result(payload, False, start)
        print(f"[stage-cache SEALED] {stage} ({key[:12]}, {count} inputs, {elapsed:.1f}s)", flush=True)
        return 0


def main():
    argv = sys.argv[1:]
    if argv and argv[0] == "run":
        argv = argv[1:]
    if "--" not in argv:
        sys.exit("stage_cache.py: missing -- before command")
    sep = argv.index("--")
    flag_args, cmd = argv[:sep], argv[sep + 1 :]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage", required=True)
    parser.add_argument("--compiler", default=None)
    parser.add_argument("--inputs", nargs="+", required=True)
    parser.add_argument("--outputs", nargs="+", default=[])
    parser.add_argument("--no-cache", action="store_true")
    args = parser.parse_args(flag_args)
    if not cmd:
        parser.error("Missing command after --")
    disable = not qualified(args.stage) or args.no_cache or os.environ.get("PRPL_STAGE_CACHE") == "0"
    sys.exit(run_cached(args.stage, args.inputs, cmd, args.compiler, disable, args.outputs))


if __name__ == "__main__":
    main()
