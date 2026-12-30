"""Measure each core crate from fresh Cargo artifacts and Rust LLVM counters."""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[1]
with (ROOT / "tooling/standards/coverage.toml").open("rb") as policy_file:
    POLICY = tomllib.load(policy_file)
CORE_CRATES = tuple(POLICY["crates"])
CACHE_INPUT_FILES = (
    "Cargo.toml",
    "Cargo.lock",
    "tooling/standards/coverage.toml",
    "scripts/verify_core_coverage.sh",
    "scripts/check_core_coverage.py",
    "scripts/coverage_rustc.sh",
    "scripts/run_conformance.py",
    "tests/hooks/test_candidate_cli.py",
    "tests/hooks/test_language_book.py",
)
CACHE_SKIP_DIRS = frozenset({"target", ".git", "__pycache__", "node_modules"})
DEFAULT_CACHE_PATH = ROOT / "target/delivery/coverage-cache.json"
DEFAULT_ARTIFACT_PATH = ROOT / "target/delivery/coverage-current.json"


def discover_crates():
    if not POLICY.get("discover_workspace", False):
        return CORE_CRATES
    with (ROOT / "Cargo.toml").open("rb") as cargo_file:
        members = tomllib.load(cargo_file).get("workspace", {}).get("members", [])
    excluded = set(POLICY.get("exclude_crates", ()))
    found = [Path(m).name for m in members if m.startswith("crates/") and Path(m).name not in excluded]
    return tuple(dict.fromkeys([*CORE_CRATES, *found]))


CRATES = discover_crates()


def enforce_crate(crate, row, failures):
    is_core = crate in CORE_CRATES
    for metric in ("lines", "branches"):
        if metric not in row:
            failures.append(f"missing {crate} {metric} counters")
            continue
        passed, total = row[metric]
        if type(passed) is not int or type(total) is not int or not 0 <= passed <= total:
            failures.append(f"invalid {crate} {metric} counters")
            continue
        minimum = POLICY[metric] if is_core else (POLICY.get("workspace_min_lines", 0) if metric == "lines" else 0)
        if is_core and (not total or passed * 100 < minimum * total):
            failures.append(f"{crate} {metric} below {minimum}%")
        elif not is_core and minimum > 0 and (not total or passed * 100 < minimum * total):
            failures.append(f"{crate} {metric} below workspace floor {minimum}%")
        print(f"{crate} {metric}: {passed}/{total} ({100 * passed / max(1, total):.2f}%)")


def enforce(rows):
    failures = []
    for crate in CRATES:
        if crate not in rows:
            failures.append(f"missing coverage for {crate}")
            continue
        enforce_crate(crate, rows[crate], failures)
    if failures:
        raise ValueError(", ".join(failures))


def executables(log):
    for line in log.read_text().splitlines():
        if line.startswith('{"reason":"compiler-artifact"'):
            item = json.loads(line)
            if item["executable"]:
                yield item


def instrumented_cli(log):
    paths = {item["executable"] for item in executables(log)
             if not item["profile"]["test"] and item["target"]["name"] == "prpl"}
    if len(paths) != 1:
        raise ValueError("expected one instrumented CLI")
    return paths.pop()


def artifacts(log):
    paths = {item["executable"] for item in executables(log) if item["profile"]["test"]}
    if not paths:
        raise ValueError("no test objects")
    paths.add(instrumented_cli(log))
    return [arg for path in sorted(paths) for arg in ("-object", path)]


def configure(work):
    workers = min(8, len(os.sched_getaffinity(0)))
    (work / "list").mkdir()
    store = json.dumps(str(work / "nextest"))
    (work / "nextest.toml").write_text(
        f'[store]\ndir={store}\n[profile.coverage.junit]\npath="junit.xml"\n'
    )
    return workers


def expected_tests(log, suites):
    built = {item["executable"] for item in executables(log) if item["profile"]["test"]}
    listed = [suite["binary-path"] for suite in suites.values()]
    if not built or set(listed) != built or len(listed) != len(built):
        raise ValueError("Coverage harnesses differ from Cargo test artifacts")
    expected = set()
    for binary, suite in suites.items():
        if suite["status"] != "listed" or suite["binary-id"] != binary:
            raise ValueError(f"Unlisted coverage harness {binary}")
        for name, case in suite["testcases"].items():
            if case["ignored"]:
                continue
            if case["filter-match"]["status"] != "matches":
                raise ValueError(f"Filtered coverage case {binary} {name}")
            expected.add((binary, name))
    if not expected:
        raise ValueError("Empty coverage test inventory")
    return expected


def verify_tests(work):
    suites = json.loads((work / "suites.json").read_bytes())["rust-suites"]
    expected = expected_tests(work / "log", suites)
    junit = ElementTree.parse(work / "nextest/coverage/junit.xml").getroot()
    observed = set()
    for suite in junit.findall("testsuite"):
        for case in suite.findall("testcase"):
            key = (suite.attrib["name"], case.attrib["name"])
            if key in observed or key not in expected or len(case):
                raise ValueError(f"Repeated, failed or unexpected coverage case {key}")
            observed.add(key)
    if expected != observed or len(expected) != int(junit.attrib["tests"]):
        raise ValueError(f"Missing coverage cases {sorted(expected - observed)[:5]}")
    print(f"Coverage verified {len(expected)} cases across {len(suites)} Cargo harnesses")
    return dict(harnesses=sorted(suites), passed=sorted(expected), elapsed_seconds=float(junit.attrib["time"]))


def report(work):
    target = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    llvm = Path(sysroot) / "lib/rustlib" / target / "bin"
    profiles = list(work.glob("*.profraw"))
    if not profiles:
        raise ValueError("no LLVM counters")
    merged = work / "all.profdata"
    subprocess.run([llvm / "llvm-profdata", "merge", "--sparse", "--failure-mode=any", *profiles, "-o", merged], check=True)
    sources = [p for c in CRATES for p in (ROOT / "crates" / c / "src").rglob("*.rs")]
    raw = subprocess.check_output([llvm / "llvm-cov", "export", "--summary-only",
                                   *artifacts(work / "log"), f"-instr-profile={merged}",
                                   "--sources", *sources], cwd=ROOT)
    exported = json.loads(raw)
    exported["prpl_execution"] = json.loads((work / "execution.json").read_text())
    exported["prpl_execution"]["doctests"] = (work / "doctests").read_text().splitlines()
    exported["prpl_execution"]["profiles"] = len(profiles)
    (work / "files.json").write_text(json.dumps(exported))
    verify_export(exported)


def verify_export(exported):
    observed = exported["prpl_execution"]
    cases = {tuple(case) for case in observed["passed"]}
    if not cases or len(cases) != len(observed["passed"]) or observed["profiles"] <= 0:
        raise ValueError("Missing or repeated instrumented tests or profiles")
    if not {suite for suite, _ in cases} <= set(observed["harnesses"]):
        raise ValueError("Recorded tests have no matching instrumentation harness")
    if not any(line.startswith("test result: ok.") for line in observed["doctests"]):
        raise ValueError("Missing Cargo documentation test results")
    files = exported["data"][0]["files"]
    rows = {crate: {"lines": [0, 0], "branches": [0, 0]} for crate in CRATES}
    for item in files:
        name = Path(item["filename"]).relative_to(ROOT / "crates").parts[0]
        for metric, counts in rows[name].items():
            stats = item["summary"][metric]
            counts[0] += stats["covered"]
            counts[1] += stats["count"]
    enforce(rows)


def _hash_file(digest, path, rel):
    if not path.is_file():
        digest.update(b"missing\0" + rel.encode("utf-8") + b"\0")
        return
    data = path.read_bytes()
    digest.update(f"file\0{rel}\0{len(data)}\0".encode("utf-8"))
    digest.update(data)
    digest.update(b"\0")


def _hash_tree(digest, base):
    rel_base = base.relative_to(ROOT).as_posix()
    if not base.is_dir():
        digest.update(b"missing-dir\0" + rel_base.encode("utf-8") + b"\0")
        return
    for dirpath, dirnames, filenames in os.walk(base):
        dirnames[:] = sorted(d for d in dirnames if d not in CACHE_SKIP_DIRS)
        for name in sorted(filenames):
            path = Path(dirpath) / name
            if path.is_file():
                _hash_file(digest, path, path.relative_to(ROOT).as_posix())


def coverage_cache_digests():
    rustc_version = subprocess.check_output(["rustc", "-vV"], text=True)
    rustc_digest = hashlib.sha256(rustc_version.encode("utf-8")).hexdigest()
    digest = hashlib.sha256()
    digest.update(b"rustc-vV\0" + rustc_version.encode("utf-8") + b"\0")
    for rel in CACHE_INPUT_FILES:
        _hash_file(digest, ROOT / rel, rel)
    _hash_tree(digest, ROOT / "tests/language")
    for crate in sorted(CRATES):
        _hash_tree(digest, ROOT / "crates" / crate)
    return digest.hexdigest(), rustc_digest


def verify_cache(cache_path=DEFAULT_CACHE_PATH, artifact_path=DEFAULT_ARTIFACT_PATH):
    if not cache_path.is_file() or not artifact_path.is_file():
        return False
    try:
        cached = json.loads(cache_path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return False
    if not isinstance(cached, dict):
        return False
    input_digest, rustc_digest = coverage_cache_digests()
    if cached.get("input_digest") != input_digest or cached.get("rustc_version_digest") != rustc_digest:
        return False
    artifact_bytes = artifact_path.read_bytes()
    if cached.get("artifact_sha256") != hashlib.sha256(artifact_bytes).hexdigest():
        return False
    try:
        verify_export(json.loads(artifact_bytes))
    except (ValueError, KeyError, TypeError, IndexError):
        return False
    print(f"Coverage cache hit ({input_digest[:12]}): verified {artifact_path.name}")
    return True


def write_cache(cache_path=DEFAULT_CACHE_PATH, artifact_path=DEFAULT_ARTIFACT_PATH):
    artifact_bytes = artifact_path.read_bytes()
    input_digest, rustc_digest = coverage_cache_digests()
    payload = {
        "input_digest": input_digest,
        "artifact_sha256": hashlib.sha256(artifact_bytes).hexdigest(),
        "rustc_version_digest": rustc_digest,
    }
    cache_path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".coverage-cache.", suffix=".tmp", dir=cache_path.parent)
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, indent=2, sort_keys=True)
            handle.write("\n")
        os.replace(tmp_path, cache_path)
    except BaseException:
        tmp_path.unlink(missing_ok=True)
        raise


def _cache_paths(args):
    cache_path = Path(args[0]).resolve() if len(args) >= 1 else DEFAULT_CACHE_PATH
    artifact_path = Path(args[1]).resolve() if len(args) >= 2 else DEFAULT_ARTIFACT_PATH
    return cache_path, artifact_path


def main(argv):
    if argv == ["--rustc-crates"]:
        print(" ".join(crate.replace("-", "_") for crate in CRATES))
        return 0
    if argv == ["--cache-key"]:
        print(coverage_cache_digests()[0])
        return 0
    if argv[:1] == ["--verify-cache"]:
        return 0 if verify_cache(*_cache_paths(argv[1:])) else 1
    if argv[:1] == ["--write-cache"]:
        write_cache(*_cache_paths(argv[1:]))
        return 0
    directory = Path(argv[0]).resolve()
    if argv[1:] == ["--cli"]:
        print(instrumented_cli(directory / "log"))
    elif argv[1:] == ["--configure"]:
        print(configure(directory))
    elif argv[1:] == ["--verify-tests"]:
        (directory / "execution.json").write_text(json.dumps(verify_tests(directory)))
    else:
        report(directory)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
