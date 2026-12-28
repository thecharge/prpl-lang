#!/usr/bin/env python3
"""End-to-end hypergraph-driven release pipeline for PRPL.

Drives single-source VERSION sync, hypergraph release planning (running only
dirty/uncached gates), reproducible packaging, site publication, GitHub Release,
Zenodo paper publication, and live HTTP verification.

Supports `--direct` override for immediate commit + push + release when
explicitly requested by the operator.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def run(cmd: list[str], env: dict[str, str] | None = None, check: bool = True) -> subprocess.CompletedProcess:
    print(f"+ {' '.join(cmd)}", flush=True)
    return subprocess.run(cmd, cwd=ROOT, env=env, check=check)


def read_version() -> str:
    return (ROOT / "VERSION").read_text(encoding="utf-8").strip()


def resolve_prpl_bin() -> str:
    cands = [ROOT / p for p in ("target/release/prpl", "target/debug/prpl") if (ROOT / p).is_file()]
    if cands:
        newest = max(cands, key=lambda p: p.stat().st_mtime)
        return str(newest)
    run(["cargo", "build", "--locked", "-p", "prpl-cli"])
    return str(ROOT / "target/debug/prpl")


def resolve_task_bin(prpl_bin: str) -> str:
    task_bin = ROOT / "target/bin/prpl-task"
    if not task_bin.is_file():
        run([prpl_bin, "build", "--level", "3", "examples/prpl_task/main.prpl", "-o", str(task_bin)])
    return str(task_bin)


def query_release_plan(prpl_bin: str, base_ref: str | None) -> dict:
    cmd = [prpl_bin, "graph", "release-plan", "--json"]
    if base_ref:
        cmd.extend(["--base", base_ref])
    proc = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    if not proc.stdout.strip():
        raise SystemExit(f"prpl graph release-plan failed ({proc.returncode}): {proc.stderr.strip()}")
    return json.loads(proc.stdout)


def maybe_commit(message: str | None) -> None:
    status = subprocess.run(["git", "status", "--porcelain"], cwd=ROOT, capture_output=True, text=True, check=True)
    if not status.stdout.strip():
        return
    if not message:
        raise SystemExit("Working tree is dirty. Pass --commit 'message' to commit changes before releasing.")
    run(["git", "add", "-A"])
    run(["git", "commit", "-m", message])


def ensure_tag(tag: str) -> None:
    existing = subprocess.run(["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag}"], cwd=ROOT, capture_output=True)
    if existing.returncode == 0:
        run(["git", "tag", "-f", tag])
    else:
        run(["git", "tag", tag])


def verify_live_urls(tag: str) -> None:
    receipt = ROOT / "dist" / tag / "live-pages-receipt.json"
    if receipt.parent.is_dir():
        run(["python3", "-B", "scripts/verify_live_pages.py", str(receipt)])
    urls = [
        f"https://github.com/thecharge/prpl-lang/releases/tag/{tag}",
        "https://prpl.sndv.xyz/",
        "https://prpl.sndv.xyz/benchmarks.html",
    ]
    for url in urls:
        req = urllib.request.Request(url, method="HEAD", headers={"User-Agent": "prpl-release-pipeline"})
        with urllib.request.urlopen(req, timeout=30) as resp:
            if resp.status >= 400:
                raise SystemExit(f"Live verification failed for {url}: HTTP {resp.status}")
            print(f"LIVE OK ({resp.status}): {url}")


def publish_zenodo_if_requested(plan: dict, force_zenodo: bool) -> None:
    if not (force_zenodo or plan.get("requires_zenodo_publish")):
        return
    if not os.environ.get("ZENODO_TOKEN", "").strip():
        print("Skipping Zenodo publish: ZENODO_TOKEN is not set in environment.")
        return
    receipt_path = ROOT / "docs/research/hypergraph-vectors/dist/zenodo_receipt.json"
    cmd = ["python3", "-B", "docs/research/hypergraph-vectors/publish_zenodo.py", "--build", "--upload", "--publish"]
    if receipt_path.is_file():
        prev = json.loads(receipt_path.read_text(encoding="utf-8"))
        if prev.get("deposition_id"):
            cmd.extend(["--record-id", str(prev["deposition_id"])])
    run(cmd)


def run_dirty_gates(task_bin: str, plan: dict, sla: int) -> None:
    dirty = [t for t in plan["dirty_tasks"] if t != "package"]
    if not dirty:
        print("Hypergraph cache hit: 0 dirty verification gates.")
        return
    print(f"Hypergraph executing {len(dirty)} dirty gate(s): {', '.join(dirty)}")
    for task in dirty:
        run([task_bin, "-t", "Taskfile.yml", task, "--sla", str(sla)])


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bump", metavar="VER", help="Set root VERSION and sync all managed files first.")
    parser.add_argument("--base", help="Git base ref for hypergraph diff/affected closure.")
    parser.add_argument("--commit", metavar="MSG", help="Stage and commit working tree changes before tagging/pushing.")
    parser.add_argument("--direct", action="store_true", help="Explicit override: direct commit, --no-verify push, and release.")
    parser.add_argument("--force-package", action="store_true", help="Force reproducible package rebuild even if cached.")
    parser.add_argument("--force-site", action="store_true", help="Force site rebuild and gh-pages publish.")
    parser.add_argument("--zenodo", action="store_true", help="Also build & publish the HyperVec paper to Zenodo.")
    parser.add_argument("--allow-pages-worktree", action="store_true", help="Authorize temporary gh-pages publish worktree.")
    parser.add_argument("--dry-run", action="store_true", help="Compute and print hypergraph release plan without publishing.")
    parser.add_argument("--sla", type=int, default=1200, help="Per-gate SLA seconds for prpl-task (default 1200).")
    return parser.parse_args(argv)


def refresh_derived_artifacts(args: argparse.Namespace, prpl_bin: str, plan: dict) -> None:
    changed = set(plan.get("changed_files") or [])
    docs_dirty = bool(args.bump) or any(
        p.startswith(("crates/prpl-config/templates/readme", "docs/readme_doc_test.prpl", "crates/prpl-config/src/cli.rs"))
        for p in changed
    )
    if docs_dirty:
        run([prpl_bin, "doc", "--readme", "docs/readme_doc_test.prpl"])
    wasm_dirty = bool(args.bump) or any(
        p.startswith(("crates/prpl-wasm-web/", "crates/prpl-lsp/", "docs/kb.json")) for p in changed
    )
    if wasm_dirty and (ROOT / "scripts/build_web_wasm.sh").is_file():
        env = dict(os.environ, RUSTFLAGS=f"--remap-path-prefix={Path.home()}=/home --remap-path-prefix={ROOT}=/src")
        run(["bash", "scripts/build_web_wasm.sh"], env=env)
    if args.force_site or plan["requires_site_rebuild"] or docs_dirty:
        run([
            "python3",
            "-B",
            "-c",
            "import json, sys; sys.path.insert(0, 'scripts'); import guide_figures; "
            "guide_figures.INDEX.write_text(json.dumps(guide_figures.inventory(), indent=2, sort_keys=True) + '\\n')",
        ])
        run(["python3", "-B", "scripts/generate_web_bundle_data.py"])
        run(["python3", "-B", "scripts/build_pages.py"])


def prepare_artifacts(args: argparse.Namespace, prpl_bin: str, plan: dict, tag: str) -> None:
    if not args.direct:
        if not plan["gates_passed"]:
            raise SystemExit(f"Hypergraph gates failed with {plan['gate_violations']} violation(s). Fix or use --direct.")
        task_bin = resolve_task_bin(prpl_bin)
        if args.force_package or plan["requires_package_rebuild"]:
            run([task_bin, "-t", "Taskfile.yml", "package", "--sla", str(args.sla)])
        run_dirty_gates(task_bin, plan, args.sla)
    elif args.force_package or not (ROOT / "dist" / tag / "SHA256SUMS.txt").is_file():
        env = dict(os.environ, PRPL_INSTALL_LOCAL="1")
        run(["bash", "scripts/package_release.sh", "--verify", f"dist/{tag}"], env=env)

    refresh_derived_artifacts(args, prpl_bin, plan)


def publish_artifacts(args: argparse.Namespace, prpl_bin: str, plan: dict, tag: str) -> None:
    maybe_commit(args.commit)
    ensure_tag(tag)
    run([prpl_bin, "graph", "snapshot", tag], check=False)

    push_flags = ["--no-verify"] if args.direct else []
    run(["git", "push", *push_flags, "origin", "main"])
    run(["git", "push", *push_flags, "-f" if args.direct else "--atomic", "origin", tag])

    notes = ROOT / "dist" / tag / f"RELEASE_NOTES_{tag}.md"
    run(["python3", "-B", "scripts/release_publication.py", "publish", f"dist/{tag}", tag, str(notes)])

    if args.force_site or plan["requires_site_rebuild"]:
        if args.allow_pages_worktree or os.environ.get("PRPL_ALLOW_PAGES_WORKTREE") == "1":
            run(["bash", "scripts/publish_pages.sh", "--allow-pages-worktree"])
        else:
            print("Note: skipping gh-pages push (pass --allow-pages-worktree or PRPL_ALLOW_PAGES_WORKTREE=1).")

    publish_zenodo_if_requested(plan, args.zenodo)
    verify_live_urls(tag)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.bump:
        run(["python3", "-B", "scripts/sync_version.py", "--set", args.bump])
    run(["python3", "-B", "scripts/sync_version.py", "--check"])

    ver = read_version()
    tag = f"v{ver}"
    prpl_bin = resolve_prpl_bin()
    plan = query_release_plan(prpl_bin, args.base)
    print(json.dumps(plan, indent=2))
    if args.dry_run:
        return 0 if plan["gates_passed"] else 1

    prepare_artifacts(args, prpl_bin, plan, tag)
    publish_artifacts(args, prpl_bin, plan, tag)
    print(f"Release {tag} completed cleanly.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
