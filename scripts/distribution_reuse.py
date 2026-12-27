"""Bind a complete local rehearsal to the distribution that passed it."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

from compare_release_stages import read_run
from check_core_coverage import verify_export
import release_benchmarks
from release_graph import snapshot, validate, verify_checks
from release_publication import inventory
from release_receipts import CACHE, ROOT, digest, fingerprint, load, seal
from site_verification import identity
from verify_release_assets import verify

PURPOSE = "release-rehearsal"
CHECKS = tuple(validate(snapshot())["check"])
REPORTS = ("checks.jsonl", "check-summary.jsonl", "exit-codes", "oracle.json", "coverage.json", "runtime-mutations.json", "selection.json",
           "stages.json", "distribution.json", "cleanup.json", "candidate.json", *release_benchmarks.REPORTS)
EPHEMERAL = {
    "PRPL_TASK_TRACE_DIR",
    "PRPL_TASK_TRACE_ID",
    "PRPL_TASK_PARENT",
    "PRPL_ALLOW_PAGES_WORKTREE",
    "PRPL_RELEASE_ID",
    "PRPL_RELEASE_EVIDENCE",
    "PRPL_RELEASE_VERIFIED_VERSION",
    "INSTA_PENDING_DIR",
    "PATH",
    "TMPDIR",
    "_",
    "SHLVL",
    "OLDPWD",
}
TOOLS = (
    "cargo", "cargo-mutants", "cargo-nextest", "cargo-deny", "rustc", "rustfmt",
    "clippy-driver", "rustdoc", "cc", "c++", "zig", "clang", "node", "npm", "python3",
    "bash", "git", "tar", "gzip", "sha256sum", "docker", "gitleaks", "vale", "uv",
    "wasm-bindgen", "wasm-opt", "z3", "cvc5", "carcara", "quint", "cbmc", "mull-runner",
    "openspec", "wasmtime", "google-chrome", "chromium", "qemu-aarch64", "qemu-riscv64",
)


def tools():
    result = {}
    for name in TOOLS:
        location = shutil.which(name)
        result[name] = [digest(Path(location).resolve(strict=True))] if location else None
    for name in ("cargo", "rustc"):
        result[name].append(subprocess.check_output([name, "-vV"], text=True))
    return result


def mutation_record(version, revision):
    folder = CACHE / "rust-mutations" / revision
    if version == "1.0.0-alpha.8.6" and (folder / "waived.json").exists():
        from mutation_qualification import WAIVER, alpha86_scope
        path = folder / "waived.json"
        decision = load(path, WAIVER)
        inputs = decision["inputs"]
        if (decision["version"] != version or decision["status"] != "WAIVED"
                or inputs["commit"] != revision or not alpha86_scope(inputs)):
            raise ValueError("Wrong release mutation waiver")
        return "waived:" + digest(path)
    return digest(folder / "verified.json")


def inputs(version):
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=all"], cwd=ROOT):
        raise ValueError("Rehearsal requires a clean checkout")
    source = identity(ROOT)
    revision = source["commit"]
    environment = {
        key: value
        for key, value in os.environ.items()
        if key not in EPHEMERAL
        and not key.startswith("ANTIGRAVITY_")
        and not key.startswith("GIT_")
    }
    return {
        "commit": revision, "version": version, "source": fingerprint(source),
        "tools": fingerprint(tools()), "environment": fingerprint(environment),
        "mutations": mutation_record(version, revision),
    }


def retained(candidate):
    return ROOT / "dist/rehearsals" / ("v" + candidate["version"]) / candidate["commit"]


def report_hashes(folder):
    return {name: digest(folder / name) for name in REPORTS}


def record(folder, candidate, compiler):
    initial = json.loads((folder / "inputs.json").read_text())
    if initial != candidate:
        raise ValueError("Distribution inputs changed during verification")
    path = retained(candidate)
    assets = inventory(path)
    verify(path, candidate["version"], candidate["commit"], compiler)
    if inventory(path) != assets:
        raise ValueError("Distribution changed during verification")
    result = dict(inputs=candidate, compiler=compiler, assets=assets)
    (folder / "candidate.json").write_text(json.dumps(result, sort_keys=True))


def verify_oracle(folder):
    rows = json.loads((folder / "oracle.json").read_bytes())
    required = {f"T{i:02d}" for i in range(1, 51)}
    for row in rows:
        if row.get("passed") is not True or row.get("detail") != "ok" or row.get("id") not in required:
            raise ValueError("Invalid, repeated or failed reference program")
        required.remove(row["id"])
    if required:
        raise ValueError(f"Missing reference programs {sorted(required)}")


def verify_runtime(folder, checks, candidate):
    run, = [row for row in checks if row["stage"] == "check.delivery.runtime-mutations"]
    report = folder / "runtime-mutations.json"
    if run.get("outputs", {}).get("target/delivery/runtime-mutations.json") != digest(report):
        raise ValueError("Changed or missing runtime mutation output")
    data = json.loads(report.read_bytes())
    if data.get("unavailable") != []:
        raise ValueError("Runtime mutation site unavailable")
    for result in (data, data["arm64"]):
        if result["cli"] != candidate["compiler"] or result["passed"] is not True or result["builds"] != 1:
            raise ValueError("Invalid runtime mutation result or compiler")


def finish(folder):
    """Called by the supervisor only after its own successful cleanup."""
    if json.loads((folder / "selection.json").read_text()) != {"exclude_tests": [], "bench_mode": "all"}:
        raise ValueError("A filtered rehearsal cannot qualify a release")
    verify_oracle(folder)
    checks = verify_checks(folder, validate(snapshot()))
    coverage, = [row for row in checks if row["stage"] == "check.delivery.coverage"]
    path = folder / "coverage.json"
    if coverage.get("outputs", {}).get("target/delivery/coverage-current.json") != digest(path):
        raise ValueError("Changed or missing coverage output")
    verify_export(json.loads(path.read_bytes()))
    summary = [json.loads(row) for row in (folder / "check-summary.jsonl").read_bytes().splitlines()]
    expected = [{name: row[name] for name in ("stage", "reused", "elapsed_ns")} for row in checks]
    if json.dumps(summary, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError("Packaged PRPL report differs from the original release checks")
    if (folder / "exit-codes").read_text().splitlines() != ["0"] * len(checks):
        raise ValueError("Packaged PRPL report differs from the original release checks")
    revision, _, cleanup = read_run(folder, current=True)
    candidate = json.loads((folder / "candidate.json").read_text())
    if candidate["inputs"]["commit"] != revision:
        raise ValueError("Distribution report has a different revision")
    verify_runtime(folder, checks, candidate)
    release_benchmarks.verify(folder, revision, candidate["compiler"], cleanup["owner"])
    payload = dict(folder=folder.name, reports=report_hashes(folder), candidate=candidate)
    seal(CACHE / PURPOSE / (revision + ".json"), PURPOSE, payload)


def validated(candidate):
    revision = candidate["commit"]
    signed = load(CACHE / PURPOSE / (revision + ".json"), PURPOSE)
    folder = ROOT / "target/delivery" / signed["folder"]
    if folder.is_symlink() or signed["reports"] != report_hashes(folder):
        raise ValueError("Rehearsal evidence changed")
    observed, _, _ = read_run(folder, current=True)
    evidence = signed["candidate"]
    if observed != revision or evidence["inputs"] != candidate:
        raise ValueError("Rehearsal does not match these release inputs")
    path = retained(candidate)
    if inventory(path) != evidence["assets"]:
        raise ValueError("Retained rehearsal bytes changed")
    verify(path, candidate["version"], revision, evidence["compiler"])
    return evidence


def reuse(candidate, output, compiler):
    evidence = validated(candidate)
    src = retained(candidate)
    shutil.copytree(src, output, symlinks=True)
    if inventory(output) != evidence["assets"]:
        raise ValueError("Distribution changed while copying")
    compiler.write_text(evidence["compiler"] + "\n")
    print("Reused the authenticated distribution receipt for", candidate["commit"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("start", "record", "verify", "reuse"))
    parser.add_argument("version")
    parser.add_argument("--folder", type=Path)
    parser.add_argument("--compiler", type=Path)
    args = parser.parse_args()
    current = inputs(args.version)
    if args.action == "start":
        (args.folder / "inputs.json").write_text(json.dumps(current))
    elif args.action == "record":
        record(args.folder, current, args.compiler.read_text().strip())
    elif args.action == "verify":
        validated(current)
    else:
        reuse(current, args.folder, args.compiler)
