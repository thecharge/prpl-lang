"""Compare the shipped Linux tools with the preceding pinned public release."""

import hashlib
import io
import json
import platform
import shutil
import tomllib
import statistics
import subprocess
import sys
import tarfile
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = "v1.0.0-alpha.2"
BASE_COMMIT = "6813bb63f785cf812735635a737636aef79e7bc1"
ARCHIVE = f"prpl-{BASE}-linux-x86_64.tar.gz"
DIGEST = "85fbd8ffc78411a6a0aac3902d95d9f327783a90e8fc44a6de58d1dc09c7d0e2"
TOOLS = ("prpl", "prpl-jq", "prpl-grep")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).splitlines()


def baseline(work, version):
    tags = git("tag", "--merged", "HEAD", "--sort=-version:refname", "--list", "v[0-9]*")
    require(next((t for t in tags if t != version), None) == BASE and version != BASE,
            "update the pinned previous release, or fetch missing release tags")
    require(git("rev-parse", f"{BASE}^{{}}") == [BASE_COMMIT], "previous release tag moved")
    archive = ROOT / "dist" / BASE / ARCHIVE
    if not archive.exists():
        archive = work / ARCHIVE
        url = f"https://github.com/thecharge/prpl-lang/releases/download/{BASE}/{ARCHIVE}"
        subprocess.run(["curl", "--proto", "=https", "--proto-redir", "=https",
                        "-fsSL", "--max-time", "180", "-o", archive, url], check=True)
    require(sha(archive) == DIGEST, "previous release checksum mismatch")
    with tarfile.open(archive, "r:gz") as bundle:
        for tool in TOOLS:
            item = bundle.getmember(f"prpl-{BASE}/{tool}")
            require(item.isfile(), f"expected regular archive member {tool}")
            with bundle.extractfile(item) as src, (work / tool).open("xb") as dest:
                shutil.copyfileobj(src, dest)
            (work / tool).chmod(0o700)


def check_original(path, level, before, run):
    """Verify unchanged sources, including the shipped unsound return annotations."""
    if path == "examples/prpl_jq/main.prpl" and level == "3":
        # Alpha.2 promised a caller-chosen T for null, booleans, text and records.
        # The corrected source must still compile, and both tools must agree on output.
        changes = [(222, "null"), (223, "bool"), (224, "bool"),
                   (225, "text"), (363, "null"), (371, "record")]
        expected = [("E005", line, f"expected generic return T, got {kind}") for line, kind in changes]
        found = [(d["code"], d["line"], d["message"]) for d in json.loads(run.stdout)]
        require((before, run.returncode, found) == (0, 3, expected), "unexpected jq migration diagnostics")
        print("Source migration: alpha.2 jq has six invalid generic returns (E005).")
    elif before == 0:
        require(run.returncode == 0, f"original {path} Level {level} no longer checks")


def compare_examples(old, new):
    files = [p for p in git("ls-tree", "-r", "--name-only", BASE, "examples") if p.endswith(".prpl")]
    require(files, "empty example inventory")
    original = old.parent / "previous"
    data = subprocess.check_output(["git", "archive", BASE_COMMIT, "examples"], cwd=ROOT)
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        archive.extractall(original, filter="data")
    results = {}
    for path in files:
        require((ROOT / path).is_file(), f"missing example {path}")
        for level in ("1", "2", "3"):
            codes = []
            for compiler, folder in ((old, original), (old, ROOT), (new, ROOT), (new, original)):
                proc = subprocess.run([compiler, "check", "--json", "--level", level, path], cwd=folder,
                                      capture_output=True, timeout=30)
                require(proc.returncode in (0, 3), f"{path} abnormal exit {proc.returncode}")
                codes.append(proc.returncode)
            require(not (0 in codes[:2] and codes[2] != 0), f"regression in {path} Level {level}: {proc.stderr[:300]!r}")
            check_original(path, level, codes[0], proc)
            results[f"{path}@{level}"] = dict(zip(
                ["previous_original", "previous_current", "candidate_current", "candidate_original"],
                codes, strict=True))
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


def main():
    candidate = Path(sys.argv[1]).resolve()
    require(candidate.name == "prpl", "expected installed prpl")
    new = candidate.parent
    version = "v" + subprocess.check_output([candidate, "--version"], text=True).strip().split()[1]
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
    require(version == "v" + manifest["workspace"]["package"]["version"], "wrong candidate version")
    out = ROOT / "target/delivery"
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        old = Path(temp)
        baseline(old, version)
        evidence = {"baseline": BASE, "archive_sha256": DIGEST, "candidate": version,
                    "revision": git("rev-parse", "HEAD")[0], "platform": platform.platform(),
                    "binaries": {v: {name: sha(folder / name) for name in TOOLS}
                                 for v, folder in [(BASE, old), (version, new)]}}
        evidence["examples"] = compare_examples(old / "prpl", candidate)
        print(f"Checked {len(evidence['examples'])} previous example paths and levels", flush=True)
        evidence.update(workloads(old, new, old))
        report = out / f"compatibility-{time.time_ns()}.json"
        report.write_text(json.dumps(evidence, indent=2) + "\n")
        print(report)
        for name in ("grep", "jq"):
            stats = evidence[name]
            print(f"{name}: median change {stats['median_change']:.2%}, threshold {stats['threshold']:.2%}")
        require(not any(evidence[name]["regression"] for name in ("grep", "jq")),
                "performance regression: investigate and rerun the full paired comparison before delivery")


if __name__ == "__main__":
    main()
