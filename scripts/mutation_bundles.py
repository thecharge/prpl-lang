"""Run changed packages with one instrumented build each, before conventional qualification."""

from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, ExitStack
import fcntl
from functools import cache
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import threading
import time
import tomllib

import mutation_plan as plan
import native_dependency
from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal
from release_stages import export_span

DRIVER = ROOT / "scripts/verify_rust_mutations_schemata.sh"
PURPOSE = "bundled-mutations"


def changed_sources(diff):
    """Mirror Mutastic's zero-context, no-renames Git diff on the candidate side."""
    files = {}
    source = None
    for line in diff.decode().split("\n"):
        if line.startswith("diff --git "):
            source = None
        elif line.startswith("+++ "):
            source = line[4:]
        elif line.startswith("Binary files "):
            raise ValueError("Cannot inventory binary Rust source")
        elif line.startswith("@@ "):
            span = re.match(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@", line)
            if not span or not source:
                raise ValueError("Unrecognized changed Rust lines")
            start, count = int(span[1]), int(span[2] or 1)
            if count:
                match = re.fullmatch(r"b/crates/(prpl-[a-z0-9-]+)/[^:\t\n]+\.rs", source)
                if not match or ".." in Path(source).parts:
                    raise ValueError(f"Unrecognized changed Rust source {source}")
                files.setdefault(match[1], {}).setdefault(source[2:], set()).update(range(start, start + count))
    return files


def selected_ids(package, files, listing):
    sites = re.findall(r"^(m[0-9a-f]+) (crates/[^:\n]+\.rs):(\d+):\d+ \S+/\S+ ", listing, re.M)
    totals = re.findall(r"^(\d+) mutants?$", listing, re.M)
    if totals != [str(len(sites))] or len({site[0] for site in sites}) != len(sites):
        raise ValueError(f"{package}: incomplete or duplicate Mutastic listing")
    if any(not name.startswith(f"crates/{package}/") for _, name, _ in sites):
        raise ValueError(f"{package}: unexpected source in Mutastic listing")
    return sorted(key for key, name, line in sites if int(line) in files.get(name, ()))


def operator_groups(listing, ids, operators):
    """Run identical return and conditional replacements independently, with both IDs required."""
    selected = set(ids)
    returns, conditions = set(), {}
    for line in listing.splitlines():
        fields = line.split(maxsplit=3)
        if len(fields) != 4 or fields[0] not in selected:
            continue
        key, location, operator, _ = fields
        if operator == "mutastic/return-value":
            returns.add(location)
        if operator == "mutastic/remove-conditional":
            conditions[key] = location
    if not returns.intersection(conditions.values()):
        return {}
    # Mutastic marks the second identical rewrite as Ignored when run together.
    # Split the operators, never the acceptance criteria. Each ID must be killed by name.
    condition = "mutastic/remove-conditional"
    return dict(groups=[
        dict(ids=sorted(selected.difference(conditions)), operators=operators + ",-" + condition),
        dict(ids=sorted(conditions), operators=condition),
    ])


def package_inventory(package, files):
    # Keep the existing extended checker scope. Confirm any empty default
    # selection against every operator before declaring a package empty.
    for operators in (["all"] if package == "prpl-check" else ["defaults", "all"]):
        listing = subprocess.check_output(
            ["mutastic", "mutants", f"crates/{package}", f"--operators={operators}"], cwd=ROOT, text=True)
        ids = selected_ids(package, files, listing)
        if ids or operators == "all":
            print(f"{package}: {len(ids)} bundled sites on changed lines ({operators})", flush=True)
            return dict(ids=ids, operators=operators, **operator_groups(listing, ids, operators))


def inventory(inputs):
    # --at rejects an entire list if even one changed line has no site.
    # Inspect one complete listing per package, including packages missed by cargo-mutants.
    diff = plan.git("diff", "--unified=0", "--no-color", "--no-ext-diff", "--no-renames",
                    "--src-prefix=a/", "--dst-prefix=b/", inputs["base"], "--", "crates/*.rs")
    selected = {pkg: package_inventory(pkg, files) for pkg, files in sorted(changed_sources(diff).items())}
    if not any(entry["ids"] for entry in selected.values()):
        raise ValueError("Missing release bundled mutation inventory")
    return selected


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


def named_tests(package, report):
    tests = set()
    for name, file in report.get("testFiles", {}).items():
        if not name.startswith(f"crates/{package}/") or ".." in Path(name).parts:
            raise ValueError(f"Unexpected mutation test source {name}")
        if (ROOT / name).read_bytes() != file["source"].encode():
            raise ValueError(f"Changed mutation test source {name}")
        for test in file["tests"]:
            if not isinstance(test["id"], str) or not test["id"].strip():
                raise ValueError("Missing test name")
            tests.add(test["id"])
    return tests


def has_witness(mutant, names):
    witnesses = mutant.get("killedBy")
    covered = mutant.get("coveredBy")
    completed = mutant.get("testsCompleted")
    if type(completed) is not int or completed < 1:
        return False
    if not isinstance(witnesses, list) or not witnesses or not isinstance(covered, list):
        return False
    return set(witnesses) <= names.intersection(covered)


# Release owner decision recorded in deliver-prpl-alpha-8/alpha86-recovery.md.
# Never apply this to another version, source, operator or result kind.
CROSS_SOURCE = "crates/prpl-backend-c11/src/cross.rs"
CROSS_SHA = "cdd31372357e961788359b0230425bd7c2955446f33b7d8f259fd5bb32f07d22"
ALPHA86_TIMEOUTS = {
    "m1716a933": (130, 9, "return-value", "true"),
    "m5020b695": (130, 9, "return-value", "false"),
    "ma42237bb": (130, 23, "logical-connector", "&&"),
    "maad27033": (134, 9, "return-value", "None"),
    "md63adb10": (138, 51, "logical-connector", "||"),
    "m109fd9d4": (276, 42, "logical-connector", "||"),
}


def timed_attempt(record, names):
    if not all(type(record[k]) is int and record[k] > 0 for k in ("duration", "testsCompleted")):
        return False
    covered = record.get("coveredBy")
    return isinstance(covered, list) and bool(names.intersection(covered))


def approved_timeouts(package, report, expected, names):
    if package != "prpl-backend-c11" or not expected or CROSS_SOURCE not in report["files"]:
        return set()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    if version != "1.0.0-alpha.8.6" or digest(ROOT / CROSS_SOURCE) != CROSS_SHA:
        return set()
    accepted = set()
    for record in report["files"][CROSS_SOURCE]["mutants"]:
        if record["status"] != "Timeout" or record["id"] not in ALPHA86_TIMEOUTS:
            continue
        start = record["location"]["start"]
        site = (start["line"], start["column"], record["mutatorName"], record["replacement"])
        if site != ALPHA86_TIMEOUTS[record["id"]] or record.get("killedBy"):
            continue
        if timed_attempt(record, names):
            accepted.add(record["id"])
    return accepted


def require_witnesses(records, names, exceptions):
    for key, mutant in records.items():
        if key not in exceptions and not has_witness(mutant, names):
            raise ValueError(f"No covering test named for {key}")


def inspect_report(package, report, expected=None):
    records = source_records(package, report)
    if expected is not None and sorted(records) != expected:
        raise ValueError(f"{package}: bundled sites differ from the release diff")
    counts = Counter(m["status"] for m in records.values())
    names = named_tests(package, report)
    exceptions = approved_timeouts(package, report, expected, names) if counts["Timeout"] else set()
    if not records or counts["Killed"] + len(exceptions) != len(records):
        missing = [key for key, mutant in records.items() if mutant["status"] != "Killed"]
        raise ValueError(f"{package}: incomplete bundled test evidence {dict(counts)}. First IDs {missing[:5]}")
    require_witnesses(records, names, exceptions)
    stats = report["mutastic"]
    if stats["passed"] is not True or stats["threshold"] != 100 or stats["score"] != 100:
        raise ValueError("Expected a complete bundled result")
    if exceptions:
        print(f"alpha.8.6 C11: {counts['Killed']} witnessed, timeout exceptions {sorted(exceptions)}", flush=True)
    return len(records)


def identity(inputs):
    return fingerprint(dict(inputs=inputs, runner=digest(Path(__file__)), driver=digest(DRIVER),
                            tool=digest(Path(shutil.which("mutastic")).resolve(strict=True))))


def verified(folder, package, key, expected):
    signed = load(folder / (package + ".receipt"), PURPOSE)
    path = folder / (package + ".json")
    if signed != dict(package=package, key=key, report=digest(path)):
        raise ValueError("Changed bundled mutation evidence")
    return inspect_report(package, json.loads(path.read_bytes()), expected)


def build_settings(work, jobs):
    # The CLI exercises the Git file inventory inside mutastic's private source copy.
    # Give the scratch copy a separate empty index and never modify the real index.
    target = work / "build"
    subprocess.run(["git", "init", "-q", target / "mutastic"], check=True)
    cpus = max(1, len(os.sched_getaffinity(0)))
    env = dict(os.environ, TMPDIR=str(work), CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS=str(cpus),
               PRPL_MUTATION_WORKERS=str(jobs), PRPL_MUTATION_THRESHOLD="100", PRPL_NO_CACHE="1",
               PRPL_CACHE_DIR=str(work / "native-cache"), XDG_CACHE_HOME=str(work / "xdg-cache"),
               ZIG_GLOBAL_CACHE_DIR=str(work / "zig-cache"), CARGO_PROFILE_TEST_DEBUG="0",
               CARGO_PROFILE_DEV_DEBUG="0")
    # Outer workers can each start a parallel sanitizer suite.
    slots = max(1, cpus // jobs)
    for var in ("NEXTEST_TEST_THREADS", "RUST_TEST_THREADS"):
        env[var] = str(min(slots, max(1, int(env.get(var, slots)))))
    for name in ("PRPL_BIN", "PRPL_COMPILER_SHA256", "CARGO_BUILD_BUILD_DIR", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"):
        env.pop(name, None)
    if Path(json_metadata(env)) != target:
        raise ValueError("Cargo target escaped bundled scratch")
    return env


def json_metadata(env):
    metadata = subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version=1"], env=env)
    return json.loads(metadata)["target_directory"]


def run_package(package, inputs, settings, output, deadline, operators):
    env, folder = settings()
    # The long CLI coverage pass can use more workers than C11 sanitizer tests.
    env = dict(env)
    if package == "prpl-backend-c11":
        env["PRPL_MUTATION_WORKERS"] = str(min(2, int(env.get("PRPL_MUTATION_WORKERS", "1"))))
    native = native_dependency.verify(folder)
    if load(native / "result.json", native_dependency.PURPOSE)["archive"] != inputs["tools"]["z3"]:
        raise ValueError("Changed mutation dependency")
    host = re.search(r"^host: (.+)$", inputs["tools"]["rustc"], re.M)[1]
    base = inputs["base"]
    config = f"target.{host}.z3"
    cmd = ["bash", DRIVER, f"crates/{package}", f"--since={base}", f"--operators={operators}",
           "--confirm-catches", "--format=brief",
           f"--report=json:{output}", "--", "--locked", "--config", f'{config}.rustc-link-search=["native={native}"]',
           "--config", f'{config}.rustc-link-lib=["static=z3","stdc++"]']
    if time.monotonic() >= deadline:
        raise TimeoutError("No mutation worker time remaining")
    status = plan.supervise(cmd, env, deadline, cwd=ROOT, operation="Bundled mutations")
    if status:
        raise subprocess.CalledProcessError(status, cmd)


def check_package(inputs, package, folder, key, execute, settings, deadline, selection):
    groups = selection.get("groups")
    if groups is None:
        return check_group(inputs, package, folder, key, execute, settings, deadline, selection)
    if not groups or sorted(site for group in groups for site in group["ids"]) != selection["ids"]:
        raise ValueError("Bundled groups must cover every original site exactly once")
    count, reused = 0, True
    for index, group in enumerate(groups):
        private = folder / f"group-{index}"
        if execute:
            private.mkdir(mode=0o700, exist_ok=True)
        if private.is_symlink() or not private.is_dir():
            raise ValueError("Invalid bundle group directory")
        group_key = fingerprint(dict(key=key, group=group))
        total, hit = check_group(inputs, package, private, group_key, execute, settings, deadline, group)
        count += total
        reused &= hit
    return count, reused


def package_closure_key(package, inputs, selection):
    """Key a crate's bundled mutation receipt on its hypergraph transitive closure."""
    import hypergraph_db
    conn = hypergraph_db.connect(hypergraph_db.DEFAULT_DB)
    try:
        closure = hypergraph_db.crate_closure_digest(conn, package, ROOT)
    finally:
        conn.close()
    return fingerprint(dict(
        package=package, closure=closure, base=inputs["base"],
        ids=selection["ids"], operators=selection["operators"],
        tools=inputs["tools"], runner=digest(Path(__file__)), driver=digest(DRIVER),
        tool=digest(Path(shutil.which("mutastic")).resolve(strict=True)),
    ))


def check_group(inputs, package, folder, key, execute, settings, deadline, selection):
    expected = selection["ids"]
    cached = True
    try:
        count = verified(folder, package, key, expected)
    except (OSError, ValueError, KeyError, TypeError):
        if not execute:
            raise
        cached = False
        path = folder / (package + ".json")
        receipt = folder / (package + ".receipt")
        receipt.unlink(missing_ok=True)
        path.unlink(missing_ok=True)
        reused_closure = False
        try:
            ckey = package_closure_key(package, inputs, selection)
            cdir = CACHE / PURPOSE / "by-closure" / package / ckey[:16]
            cpath = cdir / (package + ".json")
            if verified(cdir, package, ckey, expected) == len(expected):
                shutil.copyfile(cpath, path)
                reused_closure = True
                cached = True
        except Exception:
            reused_closure = False
        if not reused_closure:
            run_package(package, inputs, settings, path, deadline, selection["operators"])
            inspect_report(package, json.loads(path.read_bytes()), expected)
            try:
                ckey = package_closure_key(package, inputs, selection)
                cdir = CACHE / PURPOSE / "by-closure" / package / ckey[:16]
                cdir.mkdir(mode=0o700, parents=True, exist_ok=True)
                shutil.copyfile(path, cdir / (package + ".json"))
                seal(cdir / (package + ".receipt"), PURPOSE, dict(package=package, key=ckey, report=digest(cdir / (package + ".json"))))
            except Exception:
                pass
        if plan.git("status", "--porcelain") or plan.git("rev-parse", "HEAD").decode().strip() != inputs["commit"]:
            raise ValueError("Mutation inputs changed")
        seal(receipt, PURPOSE, dict(package=package, key=key, report=digest(path)))
        count = verified(folder, package, key, expected)
    return count, cached


@contextmanager
def bundle_lock(folder, deadline, execute):
    if execute:
        folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    lock = fcntl.LOCK_EX if execute else fcntl.LOCK_SH
    try:
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("No time left to acquire the mutation evidence lock")
            try:
                fcntl.flock(fd, lock | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                time.sleep(min(0.1, remaining))
        yield
    finally:
        os.close(fd)


def group_tasks(selection, folder, key, execute):
    tasks = []
    # Start the long CLI integration run alongside the first C11 group.
    # Alphabetical ordering put both C11 groups ahead of the CLI on a two-worker host.
    priority = {"prpl-cli": 0, "prpl-backend-c11": 1, "prpl-backend-llvm": 2}
    order = sorted(selection, key=lambda p: (priority.get(p, 3), p))
    for package in order:
        entry = selection[package]
        if not entry["ids"]:
            continue
        groups = entry.get("groups")
        if groups is None:
            tasks.append((package, folder, key, entry))
            continue
        if not groups or sorted(site for group in groups for site in group["ids"]) != entry["ids"]:
            raise ValueError("Bundled groups must cover every original site exactly once")
        for index, group in enumerate(groups):
            private = folder / f"group-{index}"
            if execute:
                private.mkdir(mode=0o700, exist_ok=True)
            if private.is_symlink() or not private.is_dir():
                raise ValueError("Invalid bundle group directory")
            tasks.append((package, private, fingerprint(dict(key=key, group=group)), group))
    return tasks


def collect(inputs, selection, folder, started, jobs, execute):
    key = identity(inputs)
    deadline = started + plan.LIMIT_SECONDS - plan.SHUTDOWN_SECONDS
    packages = [name for name, entry in selection.items() if entry["ids"]]
    if not packages or any(not re.fullmatch(r"prpl-[a-z0-9-]+", p) for p in selection):
        raise ValueError("Invalid bundled package selection")
    native = CACHE / native_dependency.PURPOSE / native_dependency.identity()
    with bundle_lock(folder, deadline, execute), ExitStack() as stack:
        tasks = group_tasks(selection, folder, key, execute)
        pool_size = min(2, len(tasks)) if execute and jobs > 1 else 1
        worker_jobs = jobs
        local = threading.local()

        def settings():
            if not hasattr(local, "env"):
                temp = stack.enter_context(tempfile.TemporaryDirectory(dir=plan.scratch_parent(), prefix="prpl-bundles."))
                local.env = build_settings(Path(temp), worker_jobs)
            return local.env, native

        def run_task(item):
            package, dest, group_key, group = item
            start = time.monotonic_ns()
            code, details = 1, {}
            try:
                count, cached = check_group(inputs, package, dest, group_key, execute, settings, deadline, group)
                code, details = 0, dict(reused=cached, count=count)
                print(f"{package}: verified {count} bundled mutations (reused={cached})", flush=True)
            finally:
                elapsed = time.monotonic_ns() - start
                export_span("bundle." + package, time.time_ns() - elapsed, elapsed, code, details)
                try:
                    import hypergraph_db
                    hypergraph_db.record_execution_edge(
                        hypergraph_db.DEFAULT_DB, "run:mutation_bundle", f"crate:{package}",
                        elapsed, details.get("count", 1), "error" if code else ("cached" if details.get("reused") else "ok"))
                except Exception:
                    pass

        if pool_size == 1:
            for item in tasks:
                run_task(item)
        else:
            with ThreadPoolExecutor(max_workers=pool_size) as pool:
                for future in [pool.submit(run_task, item) for item in tasks]:
                    future.result()
