"""Compare the shipped Linux tools with the preceding pinned public release."""

import argparse
import csv
import hashlib
import io
import json
import platform
import shutil
import tomllib
import statistics
import sys
import subprocess
import tarfile
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benchmarks/incremental"))
from measure import compare as compare_builds

BASE = "v1.0.0-alpha.8.5"
BASE_COMMIT = "a14217e3f2a97c76f2ee4f853632e85025eaa3da"
DIGEST = "8bcd2dc9b2e3edaedbd66d4f54e5d064473c02da12a88a7e0e57f90a4df385c9"
CLI_DIGEST = "4d433b0f0f8364bf6b54f7ce8d0e68e83243d329952c7971880d44d47236aa62"
ALPHA7_COMMIT = "058595f946c99b62670a3631e5175cffc6f1357d"
ALPHA7_DIGEST = "d543c20ef3add5f75e1998692ac4e23eef4dcd7d098246e0faf784aea38f6e6c"
ALPHA7_CLI = "792c781b74b2c2a637b742bd87cdbc6adc43123b46791ce1453f600d3deb6544"
TOOLS = ("prpl", "prpl-jq", "prpl-grep")
BACKTICKS = ROOT / "tests/language/alpha7_backticks.csv"
BACKTICKS_SHA = "12d74147ce85546cd0e8e578e2284dc17c6b3b2925a60412bc81665a049d515f"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).splitlines()


def baseline(work, version, preview):
    tags = git("tag", "--merged", "HEAD", "--sort=-version:refname", "--list", "v[0-9]*")
    if tags and tags[0] == version:
        require(git("rev-parse", f"{version}^{{}}") == git("rev-parse", "HEAD"), "candidate tag moved")
        tags = tags[1:]
    require(tags[:1] == [BASE], "update the pinned previous release, or fetch missing release tags")
    load_release(work, BASE, BASE_COMMIT, DIGEST, CLI_DIGEST)


def alpha7_baseline(work):
    load_release(work, "v1.0.0-alpha.7", ALPHA7_COMMIT, ALPHA7_DIGEST, ALPHA7_CLI)


def load_release(work, tag, commit, digest, cli_digest):
    require(git("rev-parse", f"{tag}^{{}}") == [commit], "previous release tag moved")
    name = f"prpl-{tag}-linux-x86_64.tar.gz"
    archive = ROOT / "dist" / tag / name
    if not archive.exists():
        archive = work / name
        url = f"https://github.com/thecharge/prpl-lang/releases/download/{tag}/{name}"
        subprocess.run(["curl", "--proto", "=https", "--proto-redir", "=https",
                        "-fsSL", "--max-time", "180", "-o", archive, url], check=True)
    extract_baseline(archive, work, tag, digest, cli_digest)


def extract_baseline(archive, work, tag=BASE, digest=DIGEST, cli_digest=CLI_DIGEST):
    require(sha(archive) == digest, "previous release checksum mismatch")
    with tarfile.open(archive, "r:gz") as bundle:
        for tool in TOOLS:
            item = bundle.getmember(f"prpl-{tag}/{tool}")
            require(item.isfile(), f"expected regular archive member {tool}")
            with bundle.extractfile(item) as src, (work / tool).open("xb") as dest:
                shutil.copyfileobj(src, dest)
    verify_previous_cli(work / "prpl", cli_digest)
    for tool in TOOLS:
        (work / tool).chmod(0o700)


def verify_previous_cli(compiler, expected=CLI_DIGEST):
    require(sha(compiler) == expected, "previous CLI checksum mismatch")


def diagnostic_output(compiler, selector):
    result = subprocess.run([compiler, "diag", selector], capture_output=True, timeout=15)
    require(result.returncode == 0 and result.stdout and not result.stderr,
            f"{compiler} diag {selector} failed: {result.stderr[:300]!r}")
    return result.stdout


def compare_diagnostics(old, new, render=diagnostic_output):
    """Compare both catalog formats and each independent lookup with the pinned release."""
    old_entries = json.loads(render(old, "--json"))
    try:
        new_entries = json.loads(render(new, "--json"))
    except json.JSONDecodeError as exc:
        raise ValueError(f"Diagnostic JSON invalid: {exc}") from exc
    new_by_code = {entry["code"]: entry for entry in new_entries}
    require(len(new_by_code) == len(new_entries), "Duplicate diagnostic inventory")
    for entry in old_entries:
        require(new_by_code.get(entry["code"]) == entry, f"Diagnostic JSON changed: {entry['code']}")
    old_md = render(old, "--markdown")
    new_md = set(render(new, "--markdown").splitlines())
    for line in old_md.splitlines():
        if line.startswith(b"| ") or (b"| " not in old_md and line.strip()):
            require(line in new_md, "Diagnostic Markdown changed")
    codes = [entry["code"] for entry in old_entries]
    require(codes and len(codes) == len(set(codes)), "Empty or duplicate diagnostic inventory")
    digests = {}
    for code in codes:
        expected = render(old, code)
        require(expected == render(new, code), f"Diagnostic changed: {code}")
        digests[code] = hashlib.sha256(expected).hexdigest()
    return digests


def check_original(path, level, before, run):
    """Unchanged language constructs must still check in their original sources."""
    if before == 0:
        require(run.returncode == 0, f"original {path} Level {level} no longer checks")


def backtick_contract(version, inventory=BACKTICKS, *, previous=BASE):
    if (previous, version) != ("v1.0.0-alpha.6", "v1.0.0-alpha.7"):
        return {}
    data = inventory.read_bytes()
    require(hashlib.sha256(data).hexdigest() == BACKTICKS_SHA, "changed backtick migration inventory")
    cases = {}
    for row in csv.DictReader(io.StringIO(data.decode())):
        for level in row["levels"].split():
            key = row["source"], level
            require(key not in cases, f"duplicate migration {key}")
            cases[key] = (row["diagnostic_file"], int(row["line"]))
    require(len(cases) == 222, "incomplete backtick migration inventory")
    return cases


def check_example(path, level, codes, run, expected):
    prior, prior_current, current, original = codes
    label = f"{path} Level {level}"
    require(0 not in (prior, prior_current) or current == 0, f"regression in {label}")
    if expected is None:
        check_original(path, level, prior, run)
        return None
    require(prior == 0 and current == 0 and original == run.returncode == 3,
            f"expected rejected original and accepted migration for {label}")
    file, line = expected
    required = dict(code="E001", severity="error", message="unsupported quote delimiter", file=file, line=line)
    diagnostics = json.loads(run.stdout)
    require(isinstance(diagnostics, list) and any(
        isinstance(item, dict) and required.items() <= item.items() for item in diagnostics
    ), f"missing E001 for {label} at {file}:{line}")
    return required


def compare_examples(old, new, version):
    files = [p for p in git("ls-tree", "-r", "--name-only", BASE, "examples") if p.endswith(".prpl")]
    require(files, "empty example inventory")
    original = old.parent / "previous"
    data = subprocess.check_output(["git", "archive", BASE_COMMIT, "examples"], cwd=ROOT)
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        archive.extractall(original, filter="data")
    results = {}
    pending = backtick_contract(version)
    for path in files:
        require((ROOT / path).is_file(), f"missing example {path}")
        for level in ("1", "2", "3"):
            codes = []
            for compiler, folder in ((old, original), (old, ROOT), (new, ROOT), (new, original)):
                proc = subprocess.run([compiler, "check", "--json", "--level", level, path], cwd=folder,
                                      capture_output=True, timeout=30)
                require(proc.returncode in (0, 3), f"{path} abnormal exit {proc.returncode}")
                codes.append(proc.returncode)
            diagnostic = check_example(path, level, codes, proc, pending.pop((path, level), None))
            result = dict(zip(
                ["previous_original", "previous_current", "candidate_current", "candidate_original"],
                codes, strict=True))
            if diagnostic:
                result["required_diagnostic"] = diagnostic
            results[f"{path}@{level}"] = result
    require(not pending, f"untested migrations: {sorted(pending)}")
    return results


def compare_samples(before, after):
    require(len(before) == len(after) == 10 and all(type(t) is int and t > 0 for t in before + after),
            "ten complete positive timing pairs required")
    center = statistics.median(before)
    noise = statistics.median(abs(t - center) / center for t in before)
    threshold = max(0.05, 2 * noise)
    change = (statistics.median(after) - center) / center
    return {"baseline_ns": before, "candidate_ns": after, "noise": noise,
            "threshold": threshold, "median_change": change,
            "median_ns": [center, statistics.median(after)], "worst_ns": [max(before), max(after)],
            "regression": change > threshold}


def measure(argv, expected, stdin=b""):
    start = time.perf_counter_ns()
    run = subprocess.run(argv, input=stdin, timeout=90, capture_output=True)
    elapsed = time.perf_counter_ns() - start
    require((run.returncode, run.stdout, run.stderr) == (0, expected, b""),
            f"oracle mismatch: {argv}, exit {run.returncode}, {run.stdout[:80]!r}, {run.stderr[:80]!r}")
    return elapsed


def pair(old, new, name, args, expected):
    samples = [[], []]
    for i in range(10):
        for index in ((0, 1) if i % 2 == 0 else (1, 0)):
            tool = (old, new)[index] / name
            samples[index].append(measure([tool, *args], expected))
    return compare_samples(*samples)


def workloads(old, new, work):
    for tools in (old, new):
        measure([tools / "prpl-jq", "add"], b'6\nnull\n"ab"\n', b'[1,2,3]\n[]\n["a","b"]\n')
        measure([tools / "prpl-jq", "{x: .id}"], b'{"x":3}\n', b'{"id":3}\n')
    logs, rows = work / "events.log", work / "rows.jsonl"
    with logs.open("wb") as stream:
        chunk = (b"GET /index HTTP/1.1 200\n" * 31 + b"GET /health GATEWAY_TIMEOUT\n") * 1024
        for _ in range(80):
            stream.write(chunk)
    rows.write_bytes(b'{"id":42,"kind":"event"}\n{"id":23,"kind":"other"}\n' * 32768)
    return {
        "grep": pair(old, new, "prpl-grep", ["-c", "-F", "GATEWAY_TIMEOUT", logs], b"81920\n"),
        "jq": pair(old, new, "prpl-jq", ["-r", ".id", rows], b"42\n23\n" * 32768),
        "inputs": {path.name: sha(path) for path in (logs, rows)},
    }


def verify_build_timings(timings):
    for phase in ("cold_ns", "edited_ns"):
        stats = compare_samples(timings["baseline"][phase], timings["candidate"][phase])
        print(f"{phase}: median change {stats['median_change']:.2%}, threshold {stats['threshold']:.2%}")
        require(not stats["regression"], f"native build regression during {phase}")
    edited = statistics.median(timings["candidate"]["edited_ns"])
    require(edited <= timings["limit_ns"], f"one-edit build median {edited / 1e6:.2f} ms exceeds 150 ms")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--preview", action="store_true")
    args = parser.parse_args()
    candidate = args.candidate.resolve()
    require(candidate.name == "prpl", "expected installed prpl")
    new = candidate.parent
    version = "v" + subprocess.check_output([candidate, "--version"], text=True).strip().split()[1]
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
    require(version == "v" + manifest["workspace"]["package"]["version"], "wrong candidate version")
    out = ROOT / "target/delivery"
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        old = Path(temp)
        baseline(old, version, args.preview)
        evidence = {"baseline": BASE, "archive_sha256": DIGEST, "candidate": version,
                    "revision": git("rev-parse", "HEAD")[0], "platform": platform.platform(),
                    "binaries": {v: {name: sha(folder / name) for name in TOOLS}
                                 for v, folder in [("baseline", old), ("candidate", new)]}}
        evidence["diagnostics"] = compare_diagnostics(old / "prpl", candidate)
        evidence["examples"] = compare_examples(old / "prpl", candidate, version)
        print(f"Checked {len(evidence['examples'])} previous example paths and levels", flush=True)
        evidence.update(workloads(old, new, old))
        timings = compare_builds(ROOT, old, old / "prpl", candidate)
        evidence["incremental"] = timings
        report = out / f"compatibility-{time.time_ns()}.json"
        report.write_text(json.dumps(evidence, indent=2) + "\n")
        print(report)
        for name in ("grep", "jq"):
            stats = evidence[name]
            print(f"{name}: median change {stats['median_change']:.2%}, threshold {stats['threshold']:.2%}")
        verify_build_timings(timings)
        require(not any(evidence[name]["regression"] for name in ("grep", "jq")),
                "performance regression: investigate and rerun the full paired comparison before delivery")


if __name__ == "__main__":
    main()
