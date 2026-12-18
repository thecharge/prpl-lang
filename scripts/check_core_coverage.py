"""Measure each core crate from fresh Cargo artifacts and Rust LLVM counters."""

import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
with (ROOT / "tooling/standards/coverage.toml").open("rb") as policy_file:
    POLICY = tomllib.load(policy_file)
CRATES = tuple(POLICY["crates"])


def enforce(rows):
    failures = []
    for crate in CRATES:
        if crate not in rows:
            failures.append(f"missing coverage for {crate}")
            continue
        for metric in ("lines", "branches"):
            minimum = POLICY[metric]
            if metric not in rows[crate]:
                failures.append(f"missing {crate} {metric} counters")
                continue
            passed, total = rows[crate][metric]
            if not total or passed * 100 < minimum * total:
                failures.append(f"{crate} {metric} below {minimum}%")
            print(f"{crate} {metric}: {passed}/{total} ({100 * passed / max(1, total):.2f}%)")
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


def report(work):
    target = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    llvm = Path(sysroot) / "lib/rustlib" / target / "bin"
    profiles = list(work.glob("*.profraw"))
    if not profiles:
        raise ValueError("no LLVM counters")
    merged = work / "all.profdata"
    subprocess.run([llvm / "llvm-profdata", "merge", "--sparse", *profiles, "-o", merged], check=True)
    sources = [p for c in CRATES for p in (ROOT / "crates" / c / "src").rglob("*.rs")]
    raw = subprocess.check_output([llvm / "llvm-cov", "export", "--summary-only",
                                   *artifacts(work / "log"), f"-instr-profile={merged}",
                                   "--sources", *sources], cwd=ROOT)
    files = json.loads(raw)["data"][0]["files"]
    (work / "files.json").write_bytes(raw)
    rows = {crate: {"lines": [0, 0], "branches": [0, 0]} for crate in CRATES}
    for item in files:
        name = Path(item["filename"]).relative_to(ROOT / "crates").parts[0]
        for metric, counts in rows[name].items():
            stats = item["summary"][metric]
            counts[0] += stats["covered"]
            counts[1] += stats["count"]
    enforce(rows)


if __name__ == "__main__":
    if sys.argv[1:] == ["--rustc-crates"]:
        print(" ".join(crate.replace("-", "_") for crate in CRATES))
        raise SystemExit(0)
    directory = Path(sys.argv[1]).resolve()
    if sys.argv[2:] == ["--cli"]:
        print(instrumented_cli(directory / "log"))
    else:
        report(directory)
