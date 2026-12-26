#!/usr/bin/env python3
"""Try one known detector first, then delegate everything else to the original Cargo."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from mutation_history import FAILURE, MARKER, SOURCE


def target_args(package, binary):
    owner, _, target = binary.partition("::")
    if owner != package:
        return []
    if not target:
        return ["--lib"]
    if re.fullmatch(r"bin/\w[\w-]*", target):
        return ["--bin=" + target[4:]]
    if re.fullmatch(r"\w[\w-]*", target):
        return ["--test=" + target]
    return []


def location(package, index):
    for source, lines in index.items():
        if not SOURCE.fullmatch(source) or not source.startswith(f"crates/{package}/src/"):
            continue
        path = Path(source)
        if not path.is_file() or not path.resolve().is_relative_to(Path.cwd()):
            continue
        data = path.read_bytes()
        offset = data.find(MARKER)
        if offset < 0:
            continue
        line = str(data.count(b"\n", 0, offset) + 1)
        return path, lines.get(line, {}), data[:offset].rstrip()
    return None, {}, b""


def select(args, index, directory):
    packages = [arg.split("=", 1)[1].split("@")[0] for arg in args if arg.startswith("--package=")]
    if args[:2] != ["nextest", "run"] or len(packages) != 1:
        return None, None
    package = packages[0]
    source, choices, prefix = location(package, index)
    if source is None:
        return None, None
    key = hashlib.sha256(str(source).encode()).hexdigest()
    record = directory / key
    for replacement in sorted(choices, key=len, reverse=True):
        if prefix.endswith(replacement.encode()):
            binary, test = choices[replacement]
            selectors = target_args(package, binary)
            if selectors and re.fullmatch(r"\w+(?:::\w+)*", test):
                # Old reports can predate a focused unit test. Prefer the local
                # library before starting another native conformance build.
                if (binary != package and has_unit_tests(source)
                        and re.search(r"conformance|asan_ubsan|both_books_compile|generated_trees", test)):
                    return (package, None, ["--lib"]), record
                return (binary, test, selectors), record
    binary = candidate_target(package, source, record)
    selectors = target_args(package, binary)
    return ((binary, None, selectors) if selectors else None), record


def has_unit_tests(source):
    candidates = (source, source.with_name("tests.rs"), *source.parent.glob("*_tests.rs"))
    return any(p.is_file() and not p.is_symlink() and b"#[test]" in p.read_bytes() for p in candidates)


def candidate_target(package, source, record):
    if record.is_file() and not record.is_symlink():
        return record.read_text()
    sibling = Path("crates") / package / "tests" / source.name
    if sibling.is_file() and not sibling.is_symlink():
        return f"{package}::{source.stem}"
    library = sibling.parent.parent / "src" / "lib.rs"
    if library.is_file() and has_unit_tests(source):
        return package
    matches = [p for p in sibling.parent.glob("*.rs")
               if source.stem in p.stem.split("_") and p.is_file() and not p.is_symlink()]
    return f"{package}::{min(matches).stem}" if matches else ""


def learn_failure(cargo, args, record):
    result = subprocess.run([cargo, *args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, close_fds=False)
    sys.stdout.buffer.write(result.stdout)
    match = FAILURE.search(result.stdout.decode(errors="replace"))
    if result.returncode == 100 and match:
        with tempfile.NamedTemporaryFile(dir=record.parent, mode="w", delete=False) as pending:
            pending.write(match[1])
        Path(pending.name).replace(record)
    return result.returncode


def attempt(cargo, args, predicted):
    binary, test, selectors = predicted
    build = "--no-run" in args
    command = [cargo, *args, *selectors]
    if not build and test is not None:
        # Nextest unions multiple -E expressions. Intersect the existing filters
        # with the learned name, then fall back to the full package on any doubt.
        command.extend(["--", "--exact", test])
    # Keep the same inheritable descriptors as execv, including Cargo's jobserver pipes.
    if build:
        command = [cargo, "test", *args[2:], *selectors]
    result = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, close_fds=False)
    output = result.stdout.decode(errors="replace")
    if build and result.returncode == 0:
        print(f"Prepared mutation target {binary}", flush=True)
        return 0
    failures = [name for owner, name in FAILURE.findall(output) if owner == binary]
    if not build and result.returncode == 100 and failures and (test is None or test in failures):
        print(f"Confirmed mutation detector {binary} {test or failures[0]}", flush=True)
        sys.stdout.buffer.write(result.stdout)
        return 100
    print("Prediction inconclusive. Running the ordinary package checks.", flush=True)
    return None


def baseline_build(args, *, unmutated=False):
    # There is only one build per group during the baseline. Its workers
    # can share their slots until cargo-mutants starts editing source copies.
    multi = sum(arg.startswith("--package=") for arg in args) > 1
    if args[:2] != ["nextest", "run"] or not (multi or unmutated):
        return args
    cpus = os.environ.get("PRPL_MUTATION_CPUS") or subprocess.check_output(["nproc"], text=True).strip()
    flag = "--build-jobs" if "--no-run" in args else "--test-threads"
    policy = Path(__file__).resolve().with_name("mutation_nextest.toml")
    old = f"--tool-config-file=prpl:{policy}"
    new = f"--tool-config-file=prpl:{policy.with_name('mutation_baseline.toml')}"
    return [*(new if arg == old else arg for arg in args), flag, cpus]


def main(args):
    cargo = os.environ.pop("PRPL_MUTATION_CARGO")
    os.environ["CARGO"] = cargo
    hints = Path(os.environ.pop("PRPL_MUTATION_HINTS"))
    try:
        index = json.loads(hints.read_bytes())
        predicted, record = select(args, index, hints.parent)
        if index and not predicted and not record:
            args = baseline_build(args, unmutated=True)
        if predicted:
            status = attempt(cargo, args, predicted)
            if status is not None:
                return status
        if record and "--no-run" not in args:
            return learn_failure(cargo, args, record)
    except (OSError, ValueError, TypeError, KeyError, AttributeError):
        pass
    os.execv(cargo, [cargo, *args])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
