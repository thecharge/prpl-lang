"""Compile fresh Rust mutation bundles and retain exact compiler diagnostics.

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


def build_env(work, jobs, *, deadline=None):
    limit = 3 if deadline is None else len(os.sched_getaffinity(0))
    if type(jobs) is not int or not 1 <= jobs <= limit:
        raise ValueError(f"Expected 1 to {limit} CPU slots")
    # A fixture under a repository-local TMPDIR must not inherit the owner's
    # checkout. Git still discovers repositories initialized inside the fixture.
    env = dict(isolated_env(), CARGO_TARGET_DIR=str(work / "target"), TMPDIR=str(work),
               GIT_CEILING_DIRECTORIES=str(work),
               CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="1",
               CARGO_PROFILE_TEST_DEBUG_ASSERTIONS="true", CARGO_PROFILE_TEST_OVERFLOW_CHECKS="true",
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
            "--jobs", str(jobs), "--config", 'profile.test.package."*".opt-level=0',
            "--config", f'{config}.rustc-link-search=["native={native}"]',
            "--config", f'{config}.rustc-link-lib=["static=z3","stdc++"]']
    # CLI and solver subprocesses hash the executable to identify their cache.
    # Optimize those dependencies without changing the workspace test profile.
    for crate in ("sha2", "digest", "block-buffer"):
        args.extend(["--config", f'profile.test.package."{crate}".opt-level=3'])
    for name in sorted(packages):
        args.extend(["-p", name])
    return args


def remaining(deadline, limit):
    if deadline is None:
        return limit
    seconds = deadline - time.monotonic()
    if not seconds > 0:
        raise TimeoutError("Rust bundle deadline expired")
    return min(limit, seconds)


def compile_group(work, args, env, phase, *, deadline=None):
    source = work / "source"
    print(f"{phase} at {time.strftime('%T')}", flush=True)
    start = time.monotonic()
    with (work / f"{phase}.stderr").open("w") as log:
        proc = subprocess.run(args, cwd=source, env=env, text=True, stdout=subprocess.PIPE, stderr=log,
                              timeout=remaining(deadline, 1200), check=False)
    (work / f"{phase}.jsonl").write_text(proc.stdout)
    print(f"{phase} exit {proc.returncode} in {time.monotonic()-start:.1f}s", flush=True)
    return proc


def check_executable(path, manifest, source, target, package):
    if (manifest != source / "crates" / package / "Cargo.toml" or not path.is_file()
            or path.resolve() != path or not path.is_relative_to(target.resolve())
            or not os.access(path, os.X_OK)):
        raise ValueError("Unexpected test executable")


def binaries(output, source, target, packages):
    found = {}
    finished = False
    for line in output.splitlines():
        if finished:
            raise ValueError("Unexpected Cargo output after completion")
        record = json.loads(line)
        if record.get("reason") == "build-finished":
            if record["success"] is not True:
                raise ValueError("Failed Cargo build")
            finished = True
        if record.get("reason") != "compiler-artifact" or not record["profile"].get("test"):
            continue
        manifest = Path(record["manifest_path"])
        package = manifest.parent.name
        if package not in packages or not record.get("executable"):
            continue
        path = Path(record["executable"])
        check_executable(path, manifest, source, target, package)
        key = (package, record["target"]["kind"][0], record["target"]["name"])
        if key in found or path in found.values():
            raise ValueError("Duplicate test artifact")
        found[key] = path
    if not finished or set(key[0] for key in found) != set(packages):
        raise ValueError("Missing selected test artifacts")
    return found


def test_inventory(paths, source, env, *, deadline=None):
    tests = {}
    for key, path in paths.items():
        listing = subprocess.check_output([path, "--list", "--format=terse"], cwd=source / "crates" / key[0],
                                          env=env, timeout=remaining(deadline, 30), text=True)
        names = [entry.removesuffix(": test") for entry in listing.splitlines() if entry.endswith(": test")]
        if len(set(names)) != len(names):
            raise ValueError("Duplicate named test")
        tests[key] = sorted(names)
    if {key[0] for key in paths} != {key[0] for key, names in tests.items() if names}:
        raise ValueError("No named test for selected package")
    return tests


def replace_file(path, data):
    if path.resolve() != path or (path.exists() and not path.is_file()):
        raise ValueError(f"Unexpected bundle file {path}")
    if path.exists() and path.read_bytes() == data:
        return
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as pending:
        temp = Path(pending.name)
        try:
            pending.write(data)
            pending.close()
            if path.exists():
                shutil.copymode(path, temp)
            temp.replace(path)
        finally:
            temp.unlink(missing_ok=True)


def stage(schemas, source, previous, pristine):
    for name in sorted(set(previous) - set(schemas)):
        replace_file(source / name, (pristine / name).read_bytes())
    for name, result in schemas.items():
        replace_file(source / name, result.text.encode())


def entries(paths, expected):
    return [dict(package=k[0], kind=k[1], name=k[2], path=str(path), tests=expected[k])
            for k, path in sorted(paths.items())]


def selected_packages(rows):
    if not isinstance(rows, list):
        raise ValueError("Expected ordered Cargo inventory")
    schema.validate(dict(enumerate(rows, 1)))
    packages = set()
    for row in rows:
        path = Path(row["file"])
        package = row["package"]
        if (not re.fullmatch(r"[a-zA-Z0-9_][\w-]*", package)
                or path.parts[:3] != ("crates", package, "src") or ".." in path.parts
                or path.as_posix() != row["file"] or path.suffix != ".rs"):
            raise ValueError("Invalid mutation package path")
        packages.add(package)
    return packages


def build(work, rows, jobs=3, *, deadline=None):
    """Build both Cargo test inventories without sharing their embedded binary paths."""
    work = Path(work).resolve(strict=True)
    if any(work.iterdir()):
        raise ValueError("Rust bundles require empty private scratch")
    remaining(deadline, 1200)
    source, target = work / "source", work / "target"
    packages = selected_packages(rows)
    env = build_env(work, jobs, deadline=deadline)
    native = native_dependency.verify(CACHE / native_dependency.PURPOSE / native_dependency.identity())
    args = command(packages, native, jobs)
    copy_sources(source)
    pristine = work / "pristine"
    shutil.copytree(source / "crates", pristine / "crates")
    schemas = schema.render_inventory(rows, pristine)
    replace_file(work / "inventory.json", json.dumps(rows).encode())
    print(f"{len(rows)} cases in {len(packages)} crates and {len(schemas)} source files", flush=True)
    # Integration tests embed absolute CARGO_BIN_EXE paths. Keep pristine CLI binaries intact.
    baseline_target = target / "baseline"
    clean = dict(env, CARGO_TARGET_DIR=str(baseline_target))
    baseline = compile_group(work, args, clean, "baseline", deadline=deadline)
    baseline.check_returncode()
    paths = binaries(baseline.stdout, source, baseline_target, packages)
    expected = test_inventory(paths, source, clean, deadline=deadline)
    report = compile_variants(work, rows, args, expected, env, schemas, deadline=deadline)
    report["baseline"] = entries(paths, expected)
    validate_rejections(rows, report["rejections"], report["errors"], pristine)
    remaining(deadline, 1200)
    replace_file(work / "binaries.json", json.dumps(report).encode())
    return report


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


def rejection_codes(rejections, errors):
    if not isinstance(errors, dict) or not isinstance(rejections, list) or len(errors) != len(rejections):
        raise ValueError("Missing or repeated rejection evidence")
    expected = {}
    for key, code in errors.items():
        if type(key) not in (int, str) or not re.fullmatch(r"[1-9]\d*", str(key)) or not schema.valid_rejection(code):
            raise ValueError("Invalid compiler rejection")
        expected[int(key)] = code
    return expected


def validate_rejections(rows, rejections, errors, root=ROOT):
    """Replay the rustc span attribution against pristine source at each repair."""
    selected_packages(rows)
    pending = dict(enumerate(rows, 1))
    expected = rejection_codes(rejections, errors)
    index = 0
    phase = 0
    while index < len(rejections):
        phase += 1
        label = f"bundle-{phase}"
        rendered = schema.render_inventory(pending, root)
        begin = index
        while index < len(rejections) and rejections[index]["phase"] == label:
            record = rejections[index]
            number = record["id"]
            if type(number) is not int or number not in pending or number not in expected:
                raise ValueError("Unknown or repeated rejected case")
            row = pending.pop(number)
            code = expected.pop(number)
            if (record["name"], record["file"], record["code"]) != (row["name"], row["file"], code):
                raise ValueError("Compiler rejection identity mismatch")
            observed = schema.rejected_inventory(rendered, json.dumps(record["diagnostic"]), root)
            if observed != {number: code}:
                raise ValueError("Compiler rejection does not match the changed expression")
            index += 1
        if begin == index:
            raise ValueError("Missing rejection phase")
    if expected:
        raise ValueError("Missing compiler rejection evidence")


def compile_variants(work, rows, args, expected, env, schemas, *, deadline=None):
    """Repair each failed round and restore all staged sources even on interruption."""
    source, target, pristine = work / "source", work / "target", work / "pristine"
    packages = selected_packages(rows)
    pending = dict(enumerate(rows, 1))
    errors, previous, evidence = {}, {}, []
    touched = set(schemas)
    grouped = ["cargo", "build", "--tests", "--profile", "test", "--keep-going", *args[4:]]
    try:
        for attempt in range(1, len(rows) + 2):
            phase = f"bundle-{attempt}"
            touched.update(schemas)
            stage(schemas, source, previous, pristine)
            proc = compile_group(work, grouped, env, phase, deadline=deadline)
            if proc.returncode == 0:
                proc = compile_group(work, args, env, "bundled-tests", deadline=deadline)
                proc.check_returncode()
                paths = binaries(proc.stdout, source, target, packages)
                if test_inventory(paths, source, env, deadline=deadline) != expected:
                    raise ValueError("Test inventory differs from baseline")
                if set(pending) | set(errors) != set(range(1, len(rows) + 1)):
                    raise ValueError("Incomplete Rust bundle")
                return dict(errors=errors, active=sorted(pending), binaries=entries(paths, expected),
                            rejections=evidence)
            if proc.returncode != 101:
                proc.check_returncode()
            failed_build(proc.stdout, (work / f"{phase}.stderr").read_text())
            witnesses = {}
            rejected = schema.rejected_inventory(schemas, proc.stdout, source, witnesses=witnesses)
            print(f"Identified {len(rejected)} compiler-rejected cases {Counter(rejected.values())}", flush=True)
            for number, code in sorted(rejected.items()):
                row = pending.pop(number)
                errors[number] = code
                evidence.append(dict(id=number, name=row["name"], file=row["file"], code=code,
                                     phase=phase, diagnostic=witnesses[number]))
            previous = schemas
            schemas = schema.render_inventory(pending, pristine) if pending else {}
    finally:
        stage({}, source, touched, pristine)
    raise ValueError("Grouped Rust compilation did not converge")


def main():
    cpus = sorted(os.sched_getaffinity(0))[-3:]
    os.sched_setaffinity(0, cpus)
    work = scratch()
    print(f"Scratch {work} on CPU slots {cpus}", flush=True)
    result = build(work, candidate_rows(), len(cpus))
    print(f"{len(result['active'])} active, {len(result['errors'])} compiler-rejected, "
          f"{len(result['binaries'])} test binaries", flush=True)


if __name__ == "__main__":
    main()
