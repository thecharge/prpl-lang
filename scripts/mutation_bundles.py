"""Run changed packages with one instrumented build each, before conventional qualification."""

from collections import Counter
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

import mutation_plan as plan
import native_dependency
from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal
from release_stages import export_span

DRIVER = ROOT / "scripts/verify_rust_mutations_schemata.sh"
PURPOSE = "bundled-mutations"


def source_records(package, report):
    records = {}
    for name, file in report["files"].items():
        if not name.startswith(f"crates/{package}/src/") or ".." in Path(name).parts:
            raise ValueError(f"Unexpected mutation source {name}")
        if (ROOT / name).read_bytes() != file["source"].encode():
            raise ValueError(f"Changed mutation source {name}")
        for mutant in file["mutants"]:
            key = mutant["id"]
            if not key or key in records:
                raise ValueError("Invalid or duplicate mutant")
            records[key] = mutant
    return records


def inspect_report(package, report):
    records = source_records(package, report)
    counts = Counter(m["status"] for m in records.values())
    if not records or counts["Killed"] != len(records):
        raise ValueError(f"{package}: incomplete bundled test evidence {dict(counts)}")
    for key, mutant in records.items():
        witnesses = mutant.get("killedBy")
        if not witnesses or not set(witnesses).issubset(mutant["coveredBy"]):
            raise ValueError(f"{package}: no covering test named for {key}")
    stats = report["mutastic"]
    if stats["passed"] is not True or stats["threshold"] != 100 or stats["score"] != 100:
        raise ValueError("Expected a complete bundled result")
    return len(records)


def identity(inputs):
    return fingerprint(dict(inputs=inputs, runner=digest(Path(__file__)), driver=digest(DRIVER),
                            tool=digest(Path(shutil.which("mutastic")).resolve(strict=True))))


def verified(folder, package, key):
    signed = load(folder / (package + ".receipt"), PURPOSE)
    path = folder / (package + ".json")
    if signed != dict(package=package, key=key, report=digest(path)):
        raise ValueError("Changed bundled mutation evidence")
    return inspect_report(package, json.loads(path.read_bytes()))


def build_settings(work, jobs):
    # The CLI exercises the Git file inventory inside mutastic's private source copy.
    # Give the scratch copy a separate empty index and never modify the real index.
    target = work / "build"
    subprocess.run(["git", "init", "-q", target / "mutastic"], check=True)
    env = dict(os.environ, TMPDIR=str(work), CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS=str(jobs),
               PRPL_MUTATION_WORKERS=str(jobs), PRPL_MUTATION_THRESHOLD="100", PRPL_NO_CACHE="1",
               PRPL_CACHE_DIR=str(work / "native-cache"), XDG_CACHE_HOME=str(work / "xdg-cache"),
               ZIG_GLOBAL_CACHE_DIR=str(work / "zig-cache"), CARGO_PROFILE_TEST_DEBUG="0",
               CARGO_PROFILE_DEV_DEBUG="0")
    # Outer workers can each start a parallel sanitizer suite.
    slots = max(1, len(os.sched_getaffinity(0)) // jobs)
    env["NEXTEST_TEST_THREADS"] = str(min(slots, max(1, int(env.get("NEXTEST_TEST_THREADS", slots)))))
    for name in ("PRPL_BIN", "PRPL_COMPILER_SHA256", "CARGO_BUILD_BUILD_DIR", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"):
        env.pop(name, None)
    if Path(json_metadata(env)) != target:
        raise ValueError("Cargo target escaped bundled scratch")
    return env


def json_metadata(env):
    metadata = subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version=1"], env=env)
    return json.loads(metadata)["target_directory"]


def run_package(package, base, env, output, deadline):
    native = native_dependency.verify(CACHE / native_dependency.PURPOSE / native_dependency.identity())
    host = re.search(r"^host: (.+)$", subprocess.check_output(["rustc", "-vV"], text=True), re.M)[1]
    config = f"target.{host}.z3"
    # Default operators generate no changes for the new sort and search match arms.
    operators = ["--operators=all"] if package == "prpl-check" else []
    cmd = ["bash", DRIVER, f"crates/{package}", f"--since={base}", *operators, "--confirm-catches", "--format=brief",
           f"--report=json:{output}", "--", "--locked", "--config", f'{config}.rustc-link-search=["native={native}"]',
           "--config", f'{config}.rustc-link-lib=["static=z3","stdc++"]']
    if time.monotonic() >= deadline:
        raise TimeoutError("No mutation worker time remaining")
    status = plan.supervise(cmd, env, deadline, cwd=ROOT, operation="Bundled mutations")
    if status:
        raise subprocess.CalledProcessError(status, cmd)
    inspect_report(package, json.loads(output.read_bytes()))


def check_package(inputs, package, folder, key, execute, env, temp, jobs, deadline):
    cached = True
    try:
        count = verified(folder, package, key)
    except (OSError, ValueError, KeyError, TypeError):
        if not execute:
            raise
        cached = False
        if not env:
            env.update(build_settings(Path(temp), jobs))
        path = folder / (package + ".json")
        receipt = folder / (package + ".receipt")
        receipt.unlink(missing_ok=True)
        path.unlink(missing_ok=True)
        run_package(package, inputs["base"], env, path, deadline)
        if plan.git("status", "--porcelain") or plan.git("rev-parse", "HEAD").decode().strip() != inputs["commit"]:
            raise ValueError("Mutation inputs changed")
        seal(receipt, PURPOSE, dict(package=package, key=key, report=digest(path)))
        count = verified(folder, package, key)
    return count, cached


def collect(inputs, packages, folder, started, jobs, execute):
    key = identity(inputs)
    deadline = started + plan.LIMIT_SECONDS - plan.SHUTDOWN_SECONDS
    if not packages or len(packages) != len(set(packages)) or any(not re.fullmatch(r"prpl-[a-z0-9-]+", p) for p in packages):
        raise ValueError("Invalid bundled package selection")
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=plan.scratch_parent(), prefix="prpl-bundles.") as temp:
        env = {}
        for package in sorted(packages, key=lambda p: (p in ("prpl-cli", "prpl-backend-c11"), p)):
            start = time.monotonic_ns()
            code, details = 1, {}
            try:
                count, cached = check_package(inputs, package, folder, key, execute, env, temp, jobs, deadline)
                code, details = 0, dict(reused=cached, count=count)
                print(f"{package}: verified {count} bundled mutations (reused={cached})", flush=True)
            finally:
                elapsed = time.monotonic_ns() - start
                export_span("bundle." + package, time.time_ns() - elapsed, elapsed, code, details)
