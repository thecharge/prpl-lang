"""Run Rust mutation qualification separately and authenticate complete results for HEAD."""

import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

import mutation_plan as plan
import mutation_packages as packages
import native_dependency
import toolchain_cache
from release_receipts import CACHE, digest, fingerprint, load, seal

BASE_COMMIT = "a14217e3f2a97c76f2ee4f853632e85025eaa3da"  # v1.0.0-alpha.8.5 (previous release)

PURPOSE = "rust-mutations"


def prepared_tools():
    folder = native_dependency.verify(CACHE / native_dependency.PURPOSE / native_dependency.identity())
    return {"docker": toolchain_cache.resolve(), "z3": digest(folder / "libz3.a")}


def context():
    if plan.git("status", "--porcelain", "--untracked-files=all"):
        raise ValueError("Commit the clean mutation candidate first")
    revision = plan.git("rev-parse", "HEAD").decode().strip()
    tree = plan.git("rev-parse", "HEAD^{tree}").decode().strip()
    diff = plan.git("diff", "--no-renames", "--no-ext-diff", BASE_COMMIT, revision, "--", "crates")
    tools = {name: digest(Path(shutil.which(name)).resolve()) for name in plan.TOOLS}
    for name in ("cargo", "rustc"):
        tools[name] = subprocess.check_output([name, "-vV"], text=True)
    tools.update(prepared_tools())
    inputs = dict(commit=revision, tree=tree, base=BASE_COMMIT, tools=tools,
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


def cache_key_for(inputs, names):
    return fingerprint(dict(
        base=inputs["base"],
        diff=inputs["diff"],
        tools=inputs["tools"],
        driver=inputs["driver"],
        policy=inputs["policy"],
        inventory=fingerprint(names),
    ))


def try_reuse_cached(inputs, names, destination, started):
    key = cache_key_for(inputs, names)
    cache_dir = CACHE / "rust-mutations-cache" / key
    cached_receipt = cache_dir / "verified.json"
    if not cached_receipt.is_file():
        return False
    try:
        record = load(cached_receipt, PURPOSE)
    except Exception:
        return False
    src_dir = cache_dir / record["directory"]
    if not src_dir.is_dir():
        return False
    destination.mkdir(parents=True, exist_ok=True)
    output = Path(tempfile.mkdtemp(prefix="campaign-", dir=destination))
    shutil.copytree(src_dir, output, dirs_exist_ok=True)
    result = dict(record["result"], inputs=inputs)
    result.update(seconds=plan.elapsed(started), limit_seconds=plan.LIMIT_SECONDS)
    with tempfile.TemporaryDirectory(dir=destination) as staging:
        pending = Path(staging) / "pending.json"
        seal(pending, PURPOSE, dict(directory=output.name, result=result))
        verify(inputs, destination, pending)
        plan.elapsed(started)
        pending.replace(destination / "verified.json")
    print(f"[mutation-cache HIT] reused {result['count']} verified mutations ({key[:12]})", flush=True)
    return True


def store_cached(inputs, names, output, result):
    key = cache_key_for(inputs, names)
    cache_dir = CACHE / "rust-mutations-cache" / key
    if (cache_dir / "verified.json").is_file():
        return
    cache_dir.mkdir(parents=True, exist_ok=True)
    dest_campaign = cache_dir / output.name
    if not dest_campaign.exists():
        shutil.copytree(output, dest_campaign)
    with tempfile.TemporaryDirectory(dir=cache_dir) as staging:
        pending = Path(staging) / "pending.json"
        seal(pending, PURPOSE, dict(directory=output.name, result=result))
        pending.replace(cache_dir / "verified.json")


def qualify(inputs, diff, destination, jobs, started=None):
    started = time.monotonic() if started is None else started
    rows = candidates(diff)
    names = Counter(row["name"] for row in rows)
    if try_reuse_cached(inputs, names, destination, started):
        return
    groups = packages.partition(rows, jobs, len(os.sched_getaffinity(0)))
    print(f"Qualifying {inputs['commit']} with {names.total()} mutations and {len(groups)} package groups", flush=True)
    destination.mkdir(parents=True, exist_ok=True)
    output = Path(tempfile.mkdtemp(prefix="campaign-", dir=destination))
    print(f"Mutation evidence: {output}", flush=True)
    os.environ["CARGO_MUTANTS_JOBS"] = str(jobs)
    if len(groups) > 1:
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
        verify(inputs, destination, pending)
        plan.elapsed(started)
        pending.replace(destination / "verified.json")
    store_cached(inputs, names, output, result)


def verify(inputs, destination, receipt=None):
    record = load(receipt or destination / "verified.json", PURPOSE)
    result = record["result"]
    seconds = result.get("seconds")
    if (result.get("limit_seconds") != plan.LIMIT_SECONDS or
            type(seconds) not in (int, float) or not 0 < seconds <= plan.LIMIT_SECONDS):
        raise ValueError("Missing or excessive Rust mutation duration")
    if inputs != result["inputs"]:
        raise ValueError("Mutation qualification does not match HEAD, tree, tools or policy")
    folder = destination / record["directory"]
    if "groups" in result:
        names, reports = packages.reports(folder, result["groups"], plan.checked_report, plan.digest)
        if fingerprint(names) != result["inventory"] or names.total() != result["count"]:
            raise ValueError("Mutation inventory has changed")
    else:
        reports = list(plan.checked_report(folder / "mutants.out"))
    if reports != result["reports"]:
        raise ValueError("Mutation evidence has changed")
    if receipt is None:
        print(f"Verified {result['count']} mutations for {inputs['commit']} in {seconds:.3f}s", flush=True)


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
        if args.command == "qualify":
            qualify(inputs, diff, destination, args.jobs, start)
        else:
            verify(inputs, destination)
    print(f"Rust mutation {args.command} took {time.monotonic() - start:.3f}s")


if __name__ == "__main__":
    main()
