#!/usr/bin/env python3
"""Run every PRPL test declaration through the VM and C11 on both memory policies."""
from concurrent.futures import ThreadPoolExecutor, as_completed, wait
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from run_conformance import parse_headers
from conformance_inputs import Candidate, digest
from test_inventory import ROOT, catalog, compare, discover, grouped, require, validate_inventory, validate_report

# This search consumes most of its per-trial wall budget on the debug VM.
# Start it before concurrent native linkers. Check its result in the common loop.
ISOLATED = ("examples/yesterday", "main.prpl")
STARTER = "crates/prpl-config/templates/starter"
WEB_DATA = {
    "examples/browser/examples": ("examples", "data/"),
    "examples/browser/prpl_grep": ("prpl_grep", "logs/"),
}


def setup(tree, directory, candidate, env):
    folder = tree / directory
    if directory == STARTER:
        folder.parent.mkdir(parents=True)
        subprocess.run([candidate.path, "init", "starter"], cwd=folder.parent, env=env, timeout=30,
                       capture_output=True, check=True)
        for source in (ROOT / STARTER).glob("*.prpl"):
            require((folder / source.name).read_bytes() == source.read_bytes(), "changed starter template")
        return folder
    source = Path(directory)
    if directory.startswith("examples/"):
        source = Path(*source.parts[:2])
    if directory.startswith("tests/language/conformance/"):
        source = Path("tests/language/conformance")
    shutil.copytree(ROOT / source, tree / source)
    if directory in WEB_DATA:
        project, prefix = WEB_DATA[directory]
        projects = json.loads((ROOT / "web/projects.json").read_text(encoding="utf-8"))
        files = next(p["files"] for p in projects if p["id"] == project)
        for name, text in files.items():
            if name.startswith(prefix) and ".." not in Path(name).parts:
                path = folder / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(text.encode("utf-8"))
    return folder


def run(candidate, directory, entry, cases, engine):
    with tempfile.TemporaryDirectory(prefix="prpl-test-inventory-") as work:
        candidate.check_identity()
        root = Path(work)
        env = dict(os.environ, TMPDIR=work, TEMP=work, TMP=work, PRPL_NO_CACHE="1",
                   PRPL_CACHE_DIR=str(root / "cache"), PRPL_REGISTRY=str(root / "registry"),
                   PRPL_OTEL_MODE="off")
        folder = setup(root, directory, candidate, env)
        mode = ["--vm"] if engine == "vm" else []
        level = []
        if not (folder / "pkg.toml").is_file():
            headers = parse_headers((folder / entry).read_text(encoding="utf-8"))
            level = ["--level", headers.get("level", "3")]
        cmd = [candidate.path, "test", "--ci", "--json", *mode, *level, entry]
        proc = subprocess.run(cmd, cwd=folder, env=env, text=True, capture_output=True,
                              timeout=max(180, 30 * len(cases)))
        candidate.check_identity()
        if cases[0].expected == "E043":
            require(len(cases) == 1 and proc.returncode == 3 and not proc.stdout and
                    cases[0].name in proc.stderr and "E043" in proc.stderr, "expected E043 before execution")
            return {"error": proc.stderr}
        require(not proc.stderr, f"{engine} exit {proc.returncode}: {proc.stderr[:400]}")
        report = json.loads(proc.stdout)
        validate_report(engine, cases, proc.returncode, report)
        del report["executions"]
        return report


def suite(candidate, pair, cases):
    vm = run(candidate, *pair, cases, "vm")
    native = run(candidate, *pair, cases, "c11")
    compare(vm, native)
    return sum(c.runs for c in cases)


def verify(candidate, suites):
    failures = []
    observed = 0
    with ThreadPoolExecutor(max_workers=min(6, os.cpu_count() or 1)) as workers:
        todo = {}
        pending = dict(suites)
        if ISOLATED in pending:
            first = workers.submit(suite, candidate, ISOLATED, pending.pop(ISOLATED))
            todo[first] = ISOLATED
            wait([first])
        for key, rows in sorted(pending.items(), key=lambda item: -len(item[1])):
            todo[workers.submit(suite, candidate, key, rows)] = key
        for index, result in enumerate(as_completed(todo), 1):
            try:
                observed += result.result()
            except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as error:
                path = "/".join(todo[result])
                failures.append(path)
                print(f"FAIL {path}: {error}", file=sys.stderr, flush=True)
            if index % 20 == 0:
                print(f"Compared {index}/{len(todo)} suites. Failures: {len(failures)}", flush=True)
    require(not failures, f"{len(failures)} failed suites: {', '.join(sorted(failures))}")
    return observed


def main():
    binary = Path(os.environ["PRPL_BIN"]).absolute()
    candidate = Candidate(binary, os.environ.get("PRPL_COMPILER_SHA256") or digest(binary))
    sources = discover()
    cases = catalog()
    validate_inventory(cases, sources)
    suites = grouped(cases)
    print(f"PRPL {candidate.expected}: {len(sources)} sources, {len(suites)} suites, {len(cases)} cases", flush=True)
    observed = verify(candidate, suites)
    candidate.verify()
    require(observed == sum(r.runs for r in cases), "missing trial")
    require(catalog() == cases and discover() == sources, "test inventory changed during verification")
    print(f"Verified {observed} trials on each of VM/tree, VM/slab, C11/tree and C11/slab.")


if __name__ == "__main__":
    main()
