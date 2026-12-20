"""Content-addressed, HMAC-authenticated incremental stage receipt cache."""

import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import time

from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal

SKIP_DIRS = {".git", "target", "node_modules", "__pycache__", ".stryker-tmp", ".venv", "dist"}


def collect_inputs(paths):
    inventory = {}
    for raw in paths:
        target = (ROOT / raw).resolve() if not Path(raw).is_absolute() else Path(raw).resolve()
        if not target.exists():
            inventory[str(raw)] = None
            continue
        if target.is_file():
            rel = str(target.relative_to(ROOT)) if target.is_relative_to(ROOT) else str(target)
            inventory[rel] = digest(target)
            continue
        for dirpath, dirnames, filenames in os.walk(target):
            dirnames[:] = sorted(d for d in dirnames if d not in SKIP_DIRS)
            for name in sorted(filenames):
                full = Path(dirpath) / name
                if full.is_symlink() or not full.is_file():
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
    return ["<COMPILER>" if arg in (raw, resolved) else arg for arg in items]


def stage_key(stage, inputs, command, compiler=None):
    manifest = {
        "stage": stage,
        "inputs": collect_inputs(inputs),
        "command": normalize_command(command, compiler),
        "compiler": digest(Path(compiler).resolve()) if compiler else None,
    }
    return fingerprint(manifest), len(manifest["inputs"])


def receipt_path(stage, key):
    return CACHE / "stage-cache" / stage / f"{key}.json"


def try_reuse(stage, key):
    path = receipt_path(stage, key)
    if not path.is_file():
        return None
    try:
        payload = load(path, f"stage-cache:{stage}")
    except Exception:
        return None
    if payload.get("key") != key or payload.get("stage") != stage:
        return None
    return payload


def run_cached(stage, inputs, command, compiler=None, no_cache=False):
    key, count = stage_key(stage, inputs, command, compiler)
    if not no_cache:
        hit = try_reuse(stage, key)
        if hit is not None:
            saved = hit.get("seconds", 0.0)
            print(
                f"[stage-cache HIT] {stage} ({key[:12]}, {count} inputs, saved ~{saved:.1f}s)",
                flush=True,
            )
            return 0
    started = time.monotonic()
    completed = subprocess.run(command, cwd=ROOT)
    if completed.returncode != 0:
        return completed.returncode
    elapsed = round(time.monotonic() - started, 3)
    # Recompute key after execution to guarantee inputs did not drift mid-stage.
    after_key, after_count = stage_key(stage, inputs, command, compiler)
    if after_key != key:
        print(f"[stage-cache SKIP] {stage}: inputs changed during execution", file=sys.stderr)
        return 0
    seal(
        receipt_path(stage, key),
        f"stage-cache:{stage}",
        {"key": key, "stage": stage, "inputs_count": after_count, "seconds": elapsed},
    )
    print(f"[stage-cache SEALED] {stage} ({key[:12]}, {after_count} inputs, {elapsed:.1f}s)", flush=True)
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
    parser.add_argument("--no-cache", action="store_true")
    args = parser.parse_args(flag_args)
    if not cmd:
        parser.error("Missing command after --")
    disable = args.no_cache or os.environ.get("PRPL_STAGE_CACHE") == "0"
    sys.exit(run_cached(args.stage, args.inputs, cmd, args.compiler, disable))


if __name__ == "__main__":
    main()
