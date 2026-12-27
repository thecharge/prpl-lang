"""Run Rust mutation qualification separately and authenticate complete results for HEAD."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

import mutation_plan as plan
import mutation_bundles as bundles
import mutation_packages as packages
import native_dependency
import toolchain_cache
from release_receipts import CACHE, digest, fingerprint, load, seal

from release_base import previous_commit

PURPOSE = "rust-mutations"


def prepared_tools():
    folder = native_dependency.verify(CACHE / native_dependency.PURPOSE / native_dependency.identity())
    return {"docker": toolchain_cache.resolve(), "z3": digest(folder / "libz3.a")}


def context():
    if plan.git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("Commit the clean mutation candidate first")
    revision = plan.git("rev-parse", "HEAD").decode().strip()
    tree = plan.git("rev-parse", "HEAD^{tree}").decode().strip()
    base = previous_commit()
    diff = plan.git("diff", "--no-renames", "--no-ext-diff", base, revision, "--", "crates")
    tools = {name: digest(Path(shutil.which(name)).resolve()) for name in plan.TOOLS}
    for name in ("cargo", "rustc"):
        tools[name] = subprocess.check_output([name, "-vV"], text=True)
    tools.update(prepared_tools())
    inputs = dict(commit=revision, tree=tree, base=base, tools=tools,
                  diff=hashlib.sha256(diff).hexdigest(), driver=plan.driver_inputs(),
                  policy=digest(plan.ROOT / ".cargo/mutants.toml"))
    return inputs, diff


def candidates(diff):
    result = subprocess.check_output(
        ["cargo", "mutants", "--list", "--json", "--in-diff", "/dev/stdin"],
        input=diff, cwd=plan.ROOT,
    )
    return json.loads(result)


def inventory(diff):
    names = Counter(row["name"] for row in candidates(diff))
    if not names:
        raise ValueError("Missing release mutation inventory")
    return names


def evidence(folder, inputs, names):
    hashes = plan.checked_report(folder)
    selected = Counter(row["name"] for row in json.loads((folder / "mutants.json").read_bytes()))
    if names != selected:
        raise ValueError("Selected mutations differ from the full release diff")
    return dict(inputs=inputs, inventory=fingerprint(names), count=names.total(), reports=list(hashes))


def cargo_policy(inputs):
    """Hash shared fixtures separately from the graph's per-crate Rust closures."""
    tree = plan.git("ls-tree", "-r", "-z", inputs["commit"])
    shared = hashlib.sha256()
    for entry in tree.split(b"\0"):
        if not entry:
            continue
        path = entry.split(b"\t", 1)[1]
        if path.startswith((b".agents/", b".codex/", b".github/", b"site/", b"web/")):
            continue
        if not (path.startswith(b"crates/") and path.endswith(b".rs")):
            shared.update(entry + b"\0")
    tools = {name: digest(Path(shutil.which(name)).resolve()) for name in ("zig", "git", "python3")}
    return fingerprint(dict(shared=shared.hexdigest(), host=tools,
                            inputs={k: inputs[k] for k in ("base", "tools", "policy", "driver")}))


def qualify(inputs, diff, destination, jobs, started=None, rows=None, *, bundle=False):
    started = time.monotonic() if started is None else started
    rows = candidates(diff) if rows is None else rows
    names = Counter(row["name"] for row in rows)
    if not names:
        raise ValueError("Missing release mutation inventory")
    if (destination / "verified.json").is_file():
        verify(inputs, destination, expected=names, expected_rows=rows if bundle else None)
        return
    groups = [] if bundle else packages.partition(rows, jobs, len(os.sched_getaffinity(0)))
    print(f"Qualifying {inputs['commit']} with {names.total()} mutations", flush=True)
    destination.mkdir(parents=True, exist_ok=True)
    output = Path(tempfile.mkdtemp(prefix="campaign-", dir=destination))
    print(f"Mutation evidence: {output}", flush=True)
    os.environ["CARGO_MUTANTS_JOBS"] = str(jobs)
    if bundle:
        import cargo_mutation_gate as gate
        selected, reports = gate.qualify(rows, output, started, jobs, cache_key=cargo_policy(inputs))
        if selected != names:
            raise ValueError("Cargo bundle differs from the full mutation inventory")
        result = dict(inputs=inputs, inventory=fingerprint(names), count=names.total(),
                      mode=gate.MODE, reports=reports)
    elif len(groups) > 1:
        plan.run_scope(diff, output, started, groups)
        selected, reports = packages.reports(output, groups, plan.checked_report, plan.digest)
        if selected != names:
            raise ValueError("Package reports differ from the full mutation inventory")
        result = dict(inputs=inputs, inventory=fingerprint(names), count=names.total(),
                      groups=groups, reports=reports)
    else:
        plan.run_scope(diff, output, started)
        result = evidence(output / "mutants.out", inputs, names)
    if context()[0] != inputs:
        raise ValueError("Mutation inputs changed while testing")
    result.update(seconds=plan.elapsed(started), limit_seconds=plan.LIMIT_SECONDS)
    with tempfile.TemporaryDirectory(dir=destination) as staging:
        pending = Path(staging) / "pending.json"
        seal(pending, PURPOSE, dict(directory=output.name, result=result))
        verify(inputs, destination, pending, names, expected_rows=rows if bundle else None)
        plan.elapsed(started)
        pending.replace(destination / "verified.json")


def checked_reports(folder, result, expected_rows):
    if expected_rows is not None or "mode" in result:
        import cargo_mutation_gate as gate
        if result.get("mode") != gate.MODE or "groups" in result:
            raise ValueError("Expected complete Cargo bundle evidence")
        return gate.verified(folder, expected_rows)
    if "groups" in result:
        return packages.reports(folder, result["groups"], plan.checked_report, plan.digest)
    reports = list(plan.checked_report(folder / "mutants.out"))
    rows = json.loads((folder / "mutants.out/mutants.json").read_bytes())
    return Counter(row["name"] for row in rows), reports


def verify(inputs, destination, receipt=None, expected=None, *, expected_rows=None):
    record = load(receipt or destination / "verified.json", PURPOSE)
    result = record["result"]
    seconds = result.get("seconds")
    if (result.get("limit_seconds") != plan.LIMIT_SECONDS or
            type(seconds) not in (int, float) or not 0 < seconds <= plan.LIMIT_SECONDS):
        raise ValueError("Missing or excessive Rust mutation duration")
    if inputs != result["inputs"]:
        raise ValueError("Mutation qualification does not match HEAD, tree, tools or policy")
    folder = destination / record["directory"]
    names, reports = checked_reports(folder, result, expected_rows)
    if fingerprint(names) != result["inventory"] or names.total() != result["count"]:
        raise ValueError("Mutation inventory has changed")
    if expected is not None and names != expected:
        raise ValueError("Conventional mutation sites differ from the release diff")
    if reports != result["reports"]:
        raise ValueError("Mutation evidence has changed")
    if receipt is None:
        print(f"Verified {result['count']} mutations for {inputs['commit']} in {seconds:.3f}s", flush=True)


def bundled_evidence(inputs, destination, selection, start, jobs, execute):
    receipt = destination / "packages.json"
    purpose = bundles.PURPOSE + ":packages"
    expected = dict(key=bundles.identity(inputs), packages=selection)
    if not execute and load(receipt, purpose) != expected:
        raise ValueError("Bundled mutation inputs or package inventory changed")
    bundles.collect(inputs, selection, destination / "bundles", start, jobs, execute)
    if execute:
        if context()[0] != inputs or bundles.identity(inputs) != expected["key"]:
            raise ValueError("Bundled inputs changed while testing")
        seal(receipt, purpose, expected)


def qualify_both(inputs, diff, destination, selection, start, jobs, rows):
    """Both engines share one deadline, with independent signed completion receipts."""
    destination.mkdir(parents=True, exist_ok=True)
    # Each libtest target can start its own native compilation pool.
    # Bound nested pools as well as the two outer mutation schedulers.
    os.environ.setdefault("NEXTEST_TEST_THREADS", str(max(1, len(os.sched_getaffinity(0)) // (jobs * 2))))
    with ThreadPoolExecutor(max_workers=1) as pool:
        cargo = pool.submit(qualify, inputs, diff, destination, jobs, start, rows, bundle=True)
        bundled_evidence(inputs, destination, selection, start, jobs, True)
        cargo.result()


WAIVER = "rust-mutations:waived:alpha.8.6"
ALPHA86_TREES = [
    "17b7e2312c5211d45db6953db2b4debea7fa2716",  # Cargo.toml including release version
    "153047d6f6835cbc4edee3f0011a31ddfbf62406",  # Cargo.lock
    "910d8564a14816fc9fe40cdd7f9e83175d58a63b",  # crates
    "c8abfbbf3548ab0f62ead2bf2b2b6edc7d15f8f2",  # runtime
]


def alpha86_scope(inputs):
    if inputs["base"] != "a14217e3f2a97c76f2ee4f853632e85025eaa3da":
        return False
    refs = [inputs["commit"] + ":" + path for path in ("Cargo.toml", "Cargo.lock", "crates", "runtime")]
    return plan.git("rev-parse", *refs).decode().splitlines() == ALPHA86_TREES


def waiver(inputs, destination, rows, selection, issue):
    if not alpha86_scope(inputs):
        raise ValueError("Outside the approved alpha.8.6 Rust mutation scope")
    path = destination / "waived.json"
    decision = dict(status="WAIVED", version="1.0.0-alpha.8.6", inputs=inputs,
                    decision="deliver-prpl-alpha-8/alpha86-recovery.md#rust-mutation-waiver",
                    cargo=dict(count=len(rows), inventory=fingerprint(rows)),
                    mutastic=dict(count=sum(len(item["ids"]) for item in selection.values()),
                                  inventory=fingerprint(selection), key=bundles.identity(inputs)))
    if issue:
        if context()[0] != inputs:
            raise ValueError("Changed inputs during waiver")
        seal(path, WAIVER, decision)
    if load(path, WAIVER) != decision:
        raise ValueError("Rust mutation waiver does not match the candidate")
    print(f"WAIVED by release owner for alpha.8.6 only: Cargo {len(rows)}, "
          f"Mutastic {decision['mutastic']['count']}. No mutation pass claimed.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["qualify", "verify"])
    parser.add_argument("--jobs", default=4, type=int)
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("Choose at least one worker")
    with plan.campaign_clock() as start:
        inputs, diff = context()
        destination = CACHE / PURPOSE / inputs["commit"]
        rows = candidates(diff)
        selection = bundles.inventory(inputs)
        if not rows:
            raise ValueError("Missing release conventional mutation inventory")
        if alpha86_scope(inputs):
            waiver(inputs, destination, rows, selection, args.command == "qualify")
        elif args.command == "qualify":
            qualify_both(inputs, diff, destination, selection, start, args.jobs, rows)
        else:
            verify(inputs, destination, expected=Counter(row["name"] for row in rows), expected_rows=rows)
            bundled_evidence(inputs, destination, selection, start, args.jobs, False)
    print(f"Rust mutation {args.command} took {time.monotonic() - start:.3f}s")


if __name__ == "__main__":
    main()
