"""Compile diagnostic Rust mutation bundles in private executable tmpfs.

The output is a temporary test inventory. This tool cannot issue release receipts.
"""

from collections import Counter
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

import mutation_schemata as schema
import native_dependency
from release_base import previous_commit
from release_receipts import CACHE, ROOT


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def candidate_rows():
    """Include new local sources that git diff omits before staging."""
    diff = bytearray(git("diff", "--no-renames", "--no-ext-diff", previous_commit(), "--", "crates"))
    for name in git("ls-files", "--others", "--exclude-standard", "-z", "--", "crates").split(b"\0"):
        if not name.endswith(b".rs"):
            continue
        added = subprocess.run(["git", "diff", "--no-index", "--no-ext-diff", "--", "/dev/null", name],
                               cwd=ROOT, stdout=subprocess.PIPE, check=False)
        if added.returncode != 1:
            raise ValueError(f"Cannot inventory new Rust file {name}")
        diff.extend(added.stdout)
    result = subprocess.check_output(["cargo", "mutants", "--list", "--json", "--in-diff", "/dev/stdin"],
                                     cwd=ROOT, input=bytes(diff))
    rows = json.loads(result)
    if not rows:
        raise ValueError("Empty Rust mutation inventory")
    return rows


def scratch():
    ram = Path("/dev/shm")
    kind = subprocess.check_output(["stat", "-f", "-c", "%T", ram], text=True).strip()
    if (kind != "tmpfs" or os.statvfs(ram).f_flag & (os.ST_NOEXEC | os.ST_RDONLY)
            or shutil.disk_usage(ram).free < 8 * 1024**3):
        raise ValueError("Need at least 8 GiB of free executable tmpfs")
    return Path(tempfile.mkdtemp(prefix="prpl-rust-bundle-", dir=ram))


def isolated_env():
    return {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}


def prepare_inventory_tree(destination):
    """The CLI parity suite enumerates untracked PRPL files with git ls-files -co."""
    env = isolated_env()
    subprocess.run(["git", "init", "-q", "--template=", destination], env=env, check=True)
    args = ["ls-files", "-co", "--exclude-standard", "-z", "--", "*.prpl"]
    candidate = git(*args).split(b"\0")
    scratch_files = subprocess.check_output(["git", *args], cwd=destination, env=env).split(b"\0")
    if set(scratch_files) != {name for name in candidate if not name.startswith(b"site/examples/")}:
        raise ValueError("Scratch PRPL files differ from parity inventory")


def copy_sources(destination):
    destination.mkdir()
    for entry in git("ls-files", "-co", "--exclude-standard", "-z").split(b"\0"):
        if not entry:
            continue
        path = Path(os.fsdecode(entry))
        if path.parts[0] in {".agents", ".codex", ".github", "site", "web"}:
            continue
        source = ROOT / path
        if source.is_symlink() or source.resolve() != source:
            raise ValueError(f"Unexpected linked source {path}")
        if source.exists():
            (destination / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(source, destination / path)
    prepare_inventory_tree(destination)


def build_env(work, jobs):
    if not 1 <= jobs <= 3:
        raise ValueError("Expected 1 to 3 CPU slots")
    env = dict(isolated_env(), CARGO_TARGET_DIR=str(work / "target"), TMPDIR=str(work),
               CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="1",
               CARGO_BUILD_JOBS=str(jobs), CARGO_NET_OFFLINE="true", PRPL_NO_CACHE="1",
               PRPL_CACHE_DIR=str(work / "cache"), XDG_CACHE_HOME=str(work / "xdg-cache"),
               ZIG_GLOBAL_CACHE_DIR=str(work / "zig-cache"))
    for key in ("PRPL_RUST_CASE", "PRPL_RUST_ACTIVATION", "PRPL_BIN", "PRPL_COMPILER_SHA256", "CARGO_BUILD_BUILD_DIR",
                "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "PRPL_TASK_REPORT"):
        env.pop(key, None)
    return env


def command(packages, native, jobs):
    host = re.search(r"^host: (.+)$", subprocess.check_output(["rustc", "-vV"], text=True), re.M)[1]
    config = f"target.{host}.z3"
    args = ["cargo", "test", "--tests", "--no-run", "--message-format=json", "--locked", "--offline",
            "--jobs", str(jobs),
            "--config", f'{config}.rustc-link-search=["native={native}"]',
            "--config", f'{config}.rustc-link-lib=["static=z3","stdc++"]']
    for name in sorted(packages):
        args.extend(["-p", name])
    return args


def compile_group(work, args, env, phase):
    source = work / "source"
    print(f"{phase} at {time.strftime('%T')}", flush=True)
    start = time.monotonic()
    with (work / f"{phase}.stderr").open("w") as log:
        proc = subprocess.run(args, cwd=source, env=env, text=True, stdout=subprocess.PIPE, stderr=log,
                              timeout=1200, check=False)
    (work / f"{phase}.jsonl").write_text(proc.stdout)
    print(f"{phase} exit {proc.returncode} in {time.monotonic()-start:.1f}s", flush=True)
    return proc


def binaries(output, source, target, packages):
    found = {}
    finished = False
    for line in output.splitlines():
        record = json.loads(line)
        if record.get("reason") == "build-finished":
            finished = record["success"] is True
        if record.get("reason") != "compiler-artifact" or not record["profile"].get("test"):
            continue
        manifest = Path(record["manifest_path"])
        package = manifest.parent.name
        if package not in packages or not record.get("executable"):
            continue
        path = Path(record["executable"])
        if (manifest != source / "crates" / package / "Cargo.toml" or not path.is_file()
                or not path.resolve().is_relative_to(target.resolve())):
            raise ValueError("Unexpected test executable")
        key = (package, record["target"]["kind"][0], record["target"]["name"])
        if key in found:
            raise ValueError("Duplicate test artifact")
        found[key] = path
    if not finished or set(key[0] for key in found) != set(packages):
        raise ValueError("Missing selected test artifacts")
    return found


def test_inventory(paths, source, env):
    tests = {}
    for key, path in paths.items():
        listing = subprocess.check_output([path, "--list", "--format=terse"], cwd=source / "crates" / key[0],
                                          env=env, timeout=30, text=True)
        names = [entry.removesuffix(": test") for entry in listing.splitlines() if entry.endswith(": test")]
        if len(set(names)) != len(names):
            raise ValueError("Duplicate named test")
        tests[key] = sorted(names)
    if {key[0] for key in paths} != {key[0] for key, names in tests.items() if names}:
        raise ValueError("No named test for selected package")
    return tests


def stage(schemas, source, previous, pristine):
    for name in set(previous) - set(schemas):
        shutil.copyfile(pristine / name, source / name)
    for name, result in schemas.items():
        if (source / name).read_text() != result.text:
            (source / name).write_text(result.text)


def build(work, rows, jobs=3):
    source, target = work / "source", work / "target"
    packages = {row["package"] for row in rows}
    env = build_env(work, jobs)
    native = native_dependency.verify(CACHE / native_dependency.PURPOSE / native_dependency.identity())
    args = command(packages, native, jobs)
    pending = dict(enumerate(rows, 1))
    copy_sources(source)
    pristine = work / "pristine"
    shutil.copytree(source / "crates", pristine / "crates")
    schemas = schema.render_inventory(pending, pristine)
    (work / "inventory.json").write_text(json.dumps(rows))
    print(f"{len(rows)} cases in {len(packages)} crates and {len(schemas)} source files", flush=True)
    baseline = compile_group(work, args, env, "baseline")
    baseline.check_returncode()
    expected = test_inventory(binaries(baseline.stdout, source, target, packages), source, env)
    return compile_variants(work, rows, args, expected, env, schemas)


def failed_build(output, stderr):
    """Never attribute an incomplete Cargo invocation or a build-system error to a replacement."""
    records = output.splitlines()
    if not records or json.loads(records[-1]) != {"reason": "build-finished", "success": False}:
        raise ValueError("Incomplete Cargo failure record")
    for line in stderr.splitlines():
        if line.startswith("Caused by:"):
            raise ValueError("Unattributed Cargo failure")
        if line.startswith("error:") and not re.fullmatch(
                r"error: could not compile `[^`]+` .+ due to [0-9]+ previous errors?(?:; .*)?", line):
            raise ValueError("Unexpected Cargo error: " + line)


def compile_variants(work, rows, args, expected, env, schemas):
    source, target, pristine = work / "source", work / "target", work / "pristine"
    packages = {row["package"] for row in rows}
    pending = dict(enumerate(rows, 1))
    errors, previous = {}, {}
    grouped = ["cargo", "build", "--tests", "--profile", "test", "--keep-going", *args[4:]]
    for attempt in range(1, 17):
        phase = f"bundle-{attempt}"
        stage(schemas, source, previous, pristine)
        proc = compile_group(work, grouped, env, phase)
        if proc.returncode == 0:
            phase = "bundled-tests"
            proc = compile_group(work, args, env, phase)
        if proc.returncode == 0:
            paths = binaries(proc.stdout, source, target, packages)
            if test_inventory(paths, source, env) != expected:
                raise ValueError("Test inventory differs from baseline")
            if set(pending) | set(errors) != set(range(1, len(rows) + 1)):
                raise ValueError("Incomplete Rust bundle")
            return dict(errors=errors, active=sorted(pending), binaries=[
                dict(package=k[0], kind=k[1], name=k[2], path=str(path), tests=expected[k])
                for k, path in sorted(paths.items())])
        if proc.returncode != 101:
            proc.check_returncode()
        output = proc.stdout
        failed_build(output, (work / f"{phase}.stderr").read_text())
        rejected = schema.rejected_inventory(schemas, output, source)
        print(f"Removing {len(rejected)} compiler-rejected cases {Counter(rejected.values())}", flush=True)
        for number, code in rejected.items():
            del pending[number]
            errors[number] = code
        previous = schemas
        schemas = schema.render_inventory(pending, pristine)
    raise ValueError("Grouped Rust compilation did not converge")


def main():
    cpus = sorted(os.sched_getaffinity(0))[-3:]
    os.sched_setaffinity(0, cpus)
    work = scratch()
    print(f"Scratch {work} on CPU slots {cpus}", flush=True)
    result = build(work, candidate_rows(), len(cpus))
    (work / "binaries.json").write_text(json.dumps(result))
    print(f"{len(result['active'])} active, {len(result['errors'])} compiler-rejected, "
          f"{len(result['binaries'])} test binaries", flush=True)


if __name__ == "__main__":
    main()
