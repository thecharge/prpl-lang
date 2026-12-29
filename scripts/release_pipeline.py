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
DEFAULT_RECEIPTS_PATH = ROOT / "target" / "delivery" / "release-receipts.jsonl"
REQUIRED_PROVED_GATES = frozenset({"gate-formal", "gate-standards"})
VALID_EVIDENCE = frozenset({"proved", "bounded", "tested", "unknown", "failed"})


def evidence_satisfies(actual: str, required: str) -> bool:
    act = actual.strip().lower()
    req = required.strip().lower()
    if act not in VALID_EVIDENCE or req not in VALID_EVIDENCE:
        return False
    if req == "proved":
        return act == "proved"
    if req == "bounded":
        return act in ("proved", "bounded")
    if req == "tested":
        return act in ("proved", "bounded", "tested")
    if req == "unknown":
        return act in ("proved", "bounded", "tested", "unknown")
    return False


def is_cache_hit_reason(reason: str) -> bool:
    low = reason.strip().lower()
    return low.endswith("_hit") or low in ("cached", "up-to-date", "hit")


def _receipt_str(receipt: dict, *keys: str) -> str:
    for key in keys:
        val = receipt.get(key)
        if val is not None and str(val).strip():
            return str(val).strip()
    return ""


def _missing_receipt_fields(receipt: dict, task: str) -> list[str]:
    checks = (
        ("evidence", _receipt_str(receipt, "evidence")),
        ("closure_digest", _receipt_str(receipt, "closure_digest", "input_digest")),
        ("verifier_digest", _receipt_str(receipt, "verifier_digest")),
        ("env_digest", _receipt_str(receipt, "env_digest")),
        ("toolchain_digest", _receipt_str(receipt, "toolchain_digest")),
    )
    return [f"{task}: missing required receipt field '{field}'" for field, val in checks if not val]


def validate_single_receipt(
    receipt: dict,
    required_proved: frozenset[str] = REQUIRED_PROVED_GATES,
    cold: bool = False,
) -> list[str]:
    task = _receipt_str(receipt, "task", "kind") or "unknown"
    errors = _missing_receipt_fields(receipt, task)
    reason = _receipt_str(receipt, "cache_reason")
    if cold and is_cache_hit_reason(reason):
        errors.append(f"{task}: cold mode forbids cache reuse (cache_reason={reason})")
    evidence = _receipt_str(receipt, "evidence")
    default_req = "proved" if task in required_proved else "tested"
    required = _receipt_str(receipt, "required_evidence") or default_req
    if evidence and not evidence_satisfies(evidence, required):
        errors.append(f"{task}: evidence '{evidence}' does not satisfy required '{required}'")
    return errors


def verify_evidence_receipts(
    receipts: list[dict],
    required_proved: frozenset[str] = REQUIRED_PROVED_GATES,
    cold: bool = False,
) -> list[str]:
    if not receipts:
        return ["no evidence receipts found for release authorization"]
    errors: list[str] = []
    for receipt in receipts:
        errors.extend(validate_single_receipt(receipt, required_proved=required_proved, cold=cold))
    return errors


def authorize_release_receipts(
    receipts: list[dict],
    required_proved: frozenset[str] = REQUIRED_PROVED_GATES,
    cold: bool = False,
) -> None:
    errors = verify_evidence_receipts(receipts, required_proved=required_proved, cold=cold)
    if errors:
        detail = "\n  - ".join(errors)
        raise SystemExit(f"Release evidence authorization failed:\n  - {detail}")


def _extract_json_receipts(parsed: object) -> list[dict]:
    if isinstance(parsed, list):
        return [r for r in parsed if isinstance(r, dict)]
    if isinstance(parsed, dict) and isinstance(parsed.get("receipts"), list):
        return [r for r in parsed["receipts"] if isinstance(r, dict)]
    return [parsed] if isinstance(parsed, dict) else []


def _extract_jsonl_receipt(row: object) -> dict | None:
    if not isinstance(row, dict):
        return None
    name = str(row.get("name") or "")
    attrs = row.get("attributes")
    if name.startswith("task.") and isinstance(attrs, dict):
        item = dict(attrs)
        item.setdefault("task", name.removeprefix("task."))
        return item
    return row if "evidence" in row else None


def load_receipts_file(path: Path) -> list[dict]:
    if not path.is_file():
        raise SystemExit(
            f"Release evidence authorization failed:\n  - evidence receipts file not found: {path}"
        )
    raw = path.read_text(encoding="utf-8").strip()
    if not raw:
        return []
    if raw.startswith("[") or raw.startswith("{"):
        return _extract_json_receipts(json.loads(raw))
    items = (_extract_jsonl_receipt(json.loads(line)) for line in raw.splitlines() if line.strip())
    return [item for item in items if item is not None]


def enforce_release_receipts(receipts_arg: str | None, cold: bool = False) -> None:
    path = Path(receipts_arg) if receipts_arg else DEFAULT_RECEIPTS_PATH
    receipts = load_receipts_file(path)
    authorize_release_receipts(receipts, cold=cold)


def apply_cold_mode(plan: dict) -> dict:
    updated = dict(plan)
    gate_plans = []
    all_tasks = []
    for gate in plan.get("gate_plans", []):
        entry = dict(gate)
        entry["status"] = "forced_cold"
        entry["cache_bypass"] = True
        gate_plans.append(entry)
        all_tasks.append(entry["task"])
    updated["cold"] = True
    updated["gate_plans"] = gate_plans
    updated["cached_tasks"] = []
    updated["dirty_tasks"] = all_tasks
    updated["requires_package_rebuild"] = True
    updated["ready_to_release"] = False
    return updated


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


def run_dirty_gates(task_bin: str, plan: dict, sla: int, cold: bool = False) -> None:
    dirty = [t for t in plan["dirty_tasks"] if t != "package"]
    if not dirty:
        print("Hypergraph cache hit: 0 dirty verification gates.")
        return
    mode = "cold (PRPL_NO_CACHE=1)" if cold else "hypergraph"
    print(f"Executing {len(dirty)} dirty gate(s) [{mode}]: {', '.join(dirty)}")
    env = dict(os.environ, PRPL_NO_CACHE="1") if cold else None
    extra = ["-f"] if cold else []
    for task in dirty:
        run([task_bin, *extra, "-t", "Taskfile.yml", task, "--sla", str(sla)], env=env)


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bump", metavar="VER", help="Set root VERSION and sync all managed files first.")
    parser.add_argument("--base", help="Git base ref for hypergraph diff/affected closure.")
    parser.add_argument("--commit", metavar="MSG", help="Stage and commit working tree changes before tagging/pushing.")
    parser.add_argument("--direct", action="store_true", help="Explicit override: direct commit, --no-verify push, and release.")
    parser.add_argument("--cold", action="store_true", help="Forbid cache reuse (PRPL_NO_CACHE=1) for final release authorization.")
    parser.add_argument("--receipts", metavar="PATH", help="JSON or JSONL evidence receipts file to verify before authorizing release.")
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


def prepare_artifacts(args: argparse.Namespace, prpl_bin: str, plan: dict, tag: str, cold: bool = False) -> None:
    if not args.direct:
        if not plan["gates_passed"]:
            raise SystemExit(f"Hypergraph gates failed with {plan['gate_violations']} violation(s). Fix or use --direct.")
        task_bin = resolve_task_bin(prpl_bin)
        env = dict(os.environ, PRPL_NO_CACHE="1") if cold else None
        extra = ["-f"] if cold else []
        if cold or args.force_package or plan["requires_package_rebuild"]:
            run([task_bin, *extra, "-t", "Taskfile.yml", "package", "--sla", str(args.sla)], env=env)
        run_dirty_gates(task_bin, plan, args.sla, cold=cold)
    elif args.force_package or not (ROOT / "dist" / tag / "SHA256SUMS.txt").is_file():
        env = dict(os.environ, PRPL_INSTALL_LOCAL="1")
        run(["bash", "scripts/package_release.sh", "--verify", f"dist/{tag}"], env=env)

    refresh_derived_artifacts(args, prpl_bin, plan)


def seal_local_qualification() -> None:
    candidate = ROOT / "target" / "release" / "prpl"
    if not candidate.is_file():
        return
    head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
    run([
        "python3",
        "-B",
        "scripts/release_receipts.py",
        "seal",
        "--root",
        str(ROOT),
        "--commit",
        head,
        "--candidate",
        str(candidate),
    ])


def push_release_refs(tag: str, direct: bool) -> None:
    if direct:
        run(["git", "push", "--no-verify", "--atomic", "origin", "main", f"+refs/tags/{tag}"])
        return
    run(["git", "push", "--atomic", "origin", "main", tag])


def publish_artifacts(args: argparse.Namespace, prpl_bin: str, plan: dict, tag: str) -> None:
    maybe_commit(args.commit)
    ensure_tag(tag)
    run([prpl_bin, "graph", "snapshot", tag], check=False)

    if not args.direct:
        seal_local_qualification()
    push_release_refs(tag, args.direct)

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
    cold = bool(args.cold or os.environ.get("PRPL_NO_CACHE") == "1")
    if args.bump:
        run(["python3", "-B", "scripts/sync_version.py", "--set", args.bump])
    run(["python3", "-B", "scripts/sync_version.py", "--check"])

    ver = read_version()
    tag = f"v{ver}"
    prpl_bin = resolve_prpl_bin()
    plan = query_release_plan(prpl_bin, args.base)
    if cold:
        plan = apply_cold_mode(plan)
    if args.receipts:
        enforce_release_receipts(args.receipts, cold=cold)
    print(json.dumps(plan, indent=2))
    if args.dry_run:
        return 0 if plan["gates_passed"] else 1

    # Mandatory fail-closed evidence receipt gate on every non-dry-run release.
    enforce_release_receipts(args.receipts, cold=cold)
    prepare_artifacts(args, prpl_bin, plan, tag, cold=cold)
    publish_artifacts(args, prpl_bin, plan, tag)
    print(f"Release {tag} completed cleanly.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
