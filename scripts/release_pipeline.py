#!/usr/bin/env python3
"""End-to-end hypergraph-driven release pipeline for PRPL.

Drives single-source VERSION sync, hypergraph release planning (running only
dirty/uncached gates), reproducible packaging, site publication, GitHub Release,
Zenodo paper publication, and live HTTP verification.

Accepts `--direct` for CLI compatibility without bypassing gates, sealing, or push hooks.
"""

from __future__ import annotations

import argparse
from collections.abc import Callable
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT / "scripts") not in sys.path:
    sys.path.insert(0, str(ROOT / "scripts"))
import release_budget  # noqa: E402
import release_receipts  # noqa: E402

_ACTIVE_BUDGET: release_budget.ReleaseBudgetTracker | None = None

DEFAULT_RECEIPTS_PATH = ROOT / "target" / "delivery" / "release-receipts.jsonl"
MANDATORY_GATE_POLICY: dict[str, str] = {
    "gate-standards": "proved",
    "gate-security": "tested",
    "gate-formal": "proved",
    "gate-docs-site": "tested",
    "gate-wasm-browser": "tested",
    "gate-agent-skills": "tested",
    "gate-coverage": "tested",
    "gate-mutations": "tested",
    "gate-rust": "tested",
    "gate-runtime-c11": "tested",
    "gate-conformance-examples": "tested",
    "gate-embedded-gpu-cluster": "tested",
    "gate-perf": "tested",
}
MANDATORY_GATES = frozenset(MANDATORY_GATE_POLICY)
REQUIRED_PROVED_GATES = frozenset(k for k, v in MANDATORY_GATE_POLICY.items() if v == "proved")
EVIDENCE_PRODUCER_GATES = frozenset({
    "gate-rust",
    "gate-coverage",
    "gate-mutations",
    "gate-perf",
})
GATE_EXECUTION_WAVES: tuple[tuple[tuple[str, ...], bool], ...] = (
    (
        (
            "gate-standards",
            "gate-security",
            "gate-formal",
            "gate-docs-site",
            "gate-wasm-browser",
            "gate-agent-skills",
        ),
        True,
    ),
    (("gate-coverage", "gate-mutations"), True),
    (
        (
            "gate-rust",
            "gate-runtime-c11",
            "gate-conformance-examples",
            "gate-embedded-gpu-cluster",
        ),
        True,
    ),
    (("gate-perf",), False),
)
EVIDENCE_RANK: dict[str, int] = {
    "failed": 0,
    "unknown": 1,
    "tested": 2,
    "bounded": 3,
    "proved": 4,
}
VALID_EVIDENCE = frozenset(EVIDENCE_RANK)
PASSING_STATUSES = frozenset({"passed", "ok", "up-to-date"})
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
REQUIRED_DIGEST_SPECS = (
    ("closure_digest", ("closure_digest", "input_closure_sha256", "input_digest")),
    ("verifier_digest", ("verifier_digest",)),
    ("env_digest", ("env_digest",)),
    ("toolchain_digest", ("toolchain_digest",)),
    ("output_sha256", ("output_sha256",)),
)
ZERO_TEST_KEYS = ("tests_executed", "executed_tests", "test_count", "cases_executed")
RELEASE_TARGETS: tuple[str, ...] = (
    "linux-x86_64",
    "linux-aarch64",
    "macos-aarch64",
    "macos-x86_64",
    "windows-x86_64",
)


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


def _is_valid_sha256(value: str) -> bool:
    return bool(SHA256_RE.match(value))


def _validate_digest_fields(receipt: dict, task: str, candidate_sha256: str | None) -> list[str]:
    errors: list[str] = []
    for field, keys in REQUIRED_DIGEST_SPECS:
        val = _receipt_str(receipt, *keys)
        if not val:
            errors.append(f"{task}: missing required receipt field '{field}'")
        elif not _is_valid_sha256(val):
            errors.append(f"{task}: invalid sha256 digest for '{field}'")
    for key, raw_val in receipt.items():
        if not isinstance(key, str) or not key.endswith(("_digest", "_sha256")):
            continue
        if raw_val is None or not isinstance(raw_val, str) or not _is_valid_sha256(raw_val.strip()):
            errors.append(f"{task}: invalid sha256 digest for '{key}'")
    if candidate_sha256 is not None:
        compiler_sha = _receipt_str(receipt, "compiler_sha256")
        if not compiler_sha:
            errors.append(f"{task}: missing required receipt field 'compiler_sha256'")
        elif compiler_sha != candidate_sha256:
            errors.append(f"{task}: compiler_sha256 '{compiler_sha}' does not match candidate '{candidate_sha256}'")
    return errors


def _validate_zero_tests(receipt: dict, task: str) -> list[str]:
    errors: list[str] = []
    for key in ZERO_TEST_KEYS:
        if key not in receipt or receipt[key] is None:
            continue
        val = receipt[key]
        if isinstance(val, bool) or not isinstance(val, int) or val <= 0:
            errors.append(f"{task}: zero tests executed ({key}={val!r})")
    if isinstance(receipt.get("cases"), list) and len(receipt["cases"]) == 0:
        errors.append(f"{task}: zero tests executed (cases=[])")
    return errors


def _validate_execution_status(receipt: dict, task: str, cold: bool) -> list[str]:
    errors: list[str] = []
    if "exit_code" not in receipt or receipt["exit_code"] is None:
        errors.append(f"{task}: missing required receipt field 'exit_code'")
    else:
        code = receipt["exit_code"]
        if isinstance(code, bool) or not isinstance(code, int) or code != 0:
            errors.append(f"{task}: non-zero or invalid exit_code ({code!r})")
    has_status = False
    for key in ("status", "task_status"):
        if key not in receipt or receipt[key] is None:
            continue
        has_status = True
        val = str(receipt[key]).strip().lower()
        if val not in PASSING_STATUSES:
            errors.append(f"{task}: non-passing {key} '{val}'")
        elif cold and val == "up-to-date":
            errors.append(f"{task}: cold mode forbids cache reuse ({key}={val})")
    if not has_status:
        errors.append(f"{task}: missing required receipt field 'status'")
    errors.extend(_validate_zero_tests(receipt, task))
    return errors


def _validate_cold_mode(receipt: dict, task: str, cold: bool) -> list[str]:
    if not cold:
        return []
    reason = _receipt_str(receipt, "cache_reason")
    cold_exec = receipt.get("cold") is True or receipt.get("cache_bypass") is True
    if reason and is_cache_hit_reason(reason):
        return [f"{task}: cold mode forbids cache reuse (cache_reason={reason})"]
    if not reason and not cold_exec:
        return [f"{task}: cold mode requires explicit non-empty cache_reason"]
    return []


def _validate_evidence_level(
    receipt: dict,
    task: str,
    required_proved: frozenset[str],
) -> list[str]:
    errors: list[str] = []
    policy_req = "proved" if task in required_proved else MANDATORY_GATE_POLICY.get(task, "tested")
    effective_req = policy_req
    claimed_req = _receipt_str(receipt, "required_evidence").lower()
    if claimed_req:
        if claimed_req not in VALID_EVIDENCE or claimed_req == "failed":
            errors.append(f"{task}: invalid required_evidence '{claimed_req}'")
        elif EVIDENCE_RANK[claimed_req] < EVIDENCE_RANK[policy_req]:
            errors.append(
                f"{task}: receipt required_evidence '{claimed_req}' cannot downgrade policy '{policy_req}'"
            )
        else:
            effective_req = claimed_req
    evidence = _receipt_str(receipt, "evidence").lower()
    if not evidence:
        errors.append(f"{task}: missing required receipt field 'evidence'")
    elif not evidence_satisfies(evidence, effective_req):
        errors.append(f"{task}: evidence '{evidence}' does not satisfy required '{effective_req}'")
    return errors


def _existing_prpl_bin() -> str | None:
    env_bin = os.environ.get("PRPL_BIN", "").strip()
    if env_bin and Path(env_bin).is_file():
        return env_bin
    for rel in ("target/release/prpl", "target/debug/prpl"):
        cand = ROOT / rel
        if cand.is_file():
            return str(cand)
    return None


def _canonical_receipt_digest_v2(receipt: dict) -> str:
    """Mirror prpl_query::evidence::EvidenceReceipt::canonical_digest() (receipt:v2:)."""
    kind = _receipt_str(receipt, "kind", "task", "purpose")
    evidence = _receipt_str(receipt, "evidence").lower()
    input_digest = _receipt_str(receipt, "input_digest", "closure_digest", "input_closure_sha256", "inputs")
    verifier_digest = _receipt_str(receipt, "verifier_digest", "archive")
    policy_digest = _receipt_str(receipt, "policy_digest", "method")
    toolchain_digest = _receipt_str(receipt, "toolchain_digest")
    compiler_digest = _receipt_str(receipt, "compiler_digest", "compiler_sha256") or toolchain_digest
    target_triple = _receipt_str(receipt, "target_triple", "target")
    env_digest = _receipt_str(receipt, "env_digest")
    h = hashlib.sha256()
    h.update(b"receipt:v2:")
    for part in (
        kind,
        evidence,
        input_digest,
        verifier_digest,
        policy_digest,
        compiler_digest,
        target_triple,
        toolchain_digest,
        env_digest,
    ):
        raw = part.encode("utf-8")
        h.update(len(raw).to_bytes(8, "little"))
        h.update(raw)
    return h.hexdigest()


def compute_canonical_receipt_key(receipt: dict, prpl_bin: str | None = None) -> str:
    """Compute canonical EvidenceReceipt key via `prpl graph receipt compute-key`."""
    cli = prpl_bin or _existing_prpl_bin()
    if cli:
        payload = json.dumps(receipt, sort_keys=True, separators=(",", ":"))
        proc = subprocess.run(
            [cli, "graph", "receipt", "compute-key", payload],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        out = proc.stdout.strip()
        if proc.returncode == 0 and _is_valid_sha256(out):
            return out
    return _canonical_receipt_digest_v2(receipt)


def verify_canonical_receipt(receipt: dict, prpl_bin: str | None = None) -> bool:
    """Verify a receipt's `receipt_digest` via `prpl graph receipt verify`."""
    claimed = _receipt_str(receipt, "receipt_digest")
    if not _is_valid_sha256(claimed):
        return False
    cli = prpl_bin or _existing_prpl_bin()
    if cli:
        payload = json.dumps(receipt, sort_keys=True, separators=(",", ":"))
        proc = subprocess.run(
            [cli, "graph", "receipt", "verify", payload, claimed],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        if proc.returncode == 0:
            return True
        if "unknown graph subcommand" not in proc.stderr.lower():
            return False
    return _canonical_receipt_digest_v2(receipt) == claimed


def validate_single_receipt(
    receipt: dict,
    required_proved: frozenset[str] = REQUIRED_PROVED_GATES,
    cold: bool = False,
    candidate_sha256: str | None = None,
    require_auth: bool = True,
    auth_mode: str | None = None,
    auth_key: bytes | None = None,
    pinned_pubkey_pem: bytes | None = None,
) -> list[str]:
    if not isinstance(receipt, dict):
        return ["malformed receipt record: expected JSON object"]
    task = _receipt_str(receipt, "task", "kind")
    if not task:
        return ["malformed receipt record: missing task name"]
    errors: list[str] = []
    errors.extend(_validate_digest_fields(receipt, task, candidate_sha256))
    errors.extend(_validate_execution_status(receipt, task, cold))
    errors.extend(_validate_cold_mode(receipt, task, cold))
    errors.extend(_validate_evidence_level(receipt, task, required_proved))
    if "receipt_digest" in receipt and not verify_canonical_receipt(receipt):
        errors.append(f"{task}: receipt_digest failed canonical EvidenceReceipt verification")
    if require_auth:
        ok, reason = release_receipts.verify_gate_receipt_auth(
            receipt,
            auth_mode=auth_mode,
            key=auth_key,
            pinned_pubkey_pem=pinned_pubkey_pem,
        )
        if not ok:
            errors.append(f"{task}: cryptographic receipt authentication failed ({reason})")
    return errors


def verify_evidence_receipts(
    receipts: list[dict],
    required_proved: frozenset[str] = REQUIRED_PROVED_GATES,
    cold: bool = False,
    candidate_sha256: str | None = None,
    mandatory_gates: frozenset[str] = MANDATORY_GATES,
    require_auth: bool = True,
    auth_mode: str | None = None,
    auth_key: bytes | None = None,
    pinned_pubkey_pem: bytes | None = None,
) -> list[str]:
    if not receipts:
        return ["no evidence receipts found for release authorization"]
    errors: list[str] = []
    if candidate_sha256 is not None and not _is_valid_sha256(candidate_sha256):
        errors.append("invalid candidate_sha256: expected 64-char lowercase hex SHA-256")
    seen: set[str] = set()
    seen_verifiers: dict[str, str] = {}
    for receipt in receipts:
        if not isinstance(receipt, dict):
            errors.append("malformed receipt record: expected JSON object")
            continue
        task = _receipt_str(receipt, "task", "kind")
        if not task:
            errors.append("malformed receipt record: missing task name")
            continue
        if task in seen:
            errors.append(f"{task}: duplicate gate receipt")
            continue
        seen.add(task)
        verifier = _receipt_str(receipt, "verifier_digest")
        if _is_valid_sha256(verifier):
            if verifier in seen_verifiers:
                errors.append(
                    f"{task}: duplicate verifier_digest shared with '{seen_verifiers[verifier]}' "
                    "(identical-SHA synthetic clone rejected)"
                )
            else:
                seen_verifiers[verifier] = task
        errors.extend(
            validate_single_receipt(
                receipt,
                required_proved=required_proved,
                cold=cold,
                candidate_sha256=candidate_sha256,
                require_auth=require_auth,
                auth_mode=auth_mode,
                auth_key=auth_key,
                pinned_pubkey_pem=pinned_pubkey_pem,
            )
        )
    for gate in sorted(mandatory_gates - seen):
        errors.append(f"{gate}: missing mandatory gate receipt")
    return errors


def authorize_release_receipts(
    receipts: list[dict],
    required_proved: frozenset[str] = REQUIRED_PROVED_GATES,
    cold: bool = False,
    candidate_sha256: str | None = None,
    mandatory_gates: frozenset[str] = MANDATORY_GATES,
    require_auth: bool = True,
    auth_mode: str | None = None,
    auth_key: bytes | None = None,
    pinned_pubkey_pem: bytes | None = None,
) -> None:
    errors = verify_evidence_receipts(
        receipts,
        required_proved=required_proved,
        cold=cold,
        candidate_sha256=candidate_sha256,
        mandatory_gates=mandatory_gates,
        require_auth=require_auth,
        auth_mode=auth_mode,
        auth_key=auth_key,
        pinned_pubkey_pem=pinned_pubkey_pem,
    )
    if errors:
        detail = "\n  - ".join(errors)
        raise SystemExit(f"Release evidence authorization failed:\n  - {detail}")


def _extract_json_receipts(parsed: object) -> list[dict]:
    if isinstance(parsed, list):
        return [r for r in parsed if isinstance(r, dict)]
    if isinstance(parsed, dict) and isinstance(parsed.get("receipts"), list):
        return [r for r in parsed["receipts"] if isinstance(r, dict)]
    if isinstance(parsed, dict):
        item = _extract_jsonl_receipt(parsed)
        return [item] if item is not None else []
    return []


def _extract_jsonl_receipt(row: object) -> dict | None:
    if not isinstance(row, dict):
        return None
    name = str(row.get("name") or "")
    attrs = row.get("attributes")
    if name.startswith("task.") and isinstance(attrs, dict):
        item = dict(attrs)
        item.setdefault("task", name.removeprefix("task."))
        return item
    if name and isinstance(attrs, dict) and "task" not in row and "evidence" not in row:
        return None
    return row


def load_receipts_file(path: Path) -> list[dict]:
    if not path.is_file():
        raise SystemExit(
            f"Release evidence authorization failed:\n  - evidence receipts file not found: {path}"
        )
    raw = path.read_text(encoding="utf-8").strip()
    if not raw:
        return []
    try:
        return _extract_json_receipts(json.loads(raw))
    except json.JSONDecodeError:
        items = (_extract_jsonl_receipt(json.loads(line)) for line in raw.splitlines() if line.strip())
        return [item for item in items if item is not None]


def _candidate_sha256(path: Path) -> str | None:
    if path.is_symlink() or not path.is_file():
        return None
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def enforce_release_receipts(
    receipts_arg: str | None,
    cold: bool = False,
    candidate_sha256: str | None = None,
) -> list[dict]:
    path = Path(receipts_arg) if receipts_arg else DEFAULT_RECEIPTS_PATH
    receipts = load_receipts_file(path)
    authorize_release_receipts(receipts, cold=cold, candidate_sha256=candidate_sha256)
    return receipts


def target_identity(candidate_sha256: str, target: str) -> str:
    return hashlib.sha256(f"{candidate_sha256}:{target}".encode("utf-8")).hexdigest()


def validate_platform_evidence(record: object, target: str, candidate_sha256: str) -> list[str]:
    if not isinstance(record, dict):
        return [f"{target}: malformed platform evidence record"]
    errors: list[str] = []
    if record.get("target") != target:
        errors.append(f"{target}: evidence target mismatch ({record.get('target')!r})")
    if record.get("candidate_sha256") != candidate_sha256:
        errors.append(f"{target}: evidence candidate_sha256 mismatch")
    if record.get("status") != "passed" or record.get("exit_code") != 0:
        errors.append(f"{target}: platform evidence status/exit_code not passing")
    for flag in ("unit_tests_passed", "tool_smoke_passed", "vm_native_parity_passed", "tls_capability_probe_passed"):
        if record.get(flag) is not True:
            errors.append(f"{target}: platform evidence missing passing '{flag}'")
    if "unit_tests_executed" in record:
        count = record["unit_tests_executed"]
        if isinstance(count, bool) or not isinstance(count, int) or count <= 0:
            errors.append(f"{target}: platform evidence reported zero unit_tests_executed")
    return errors


def _load_platform_evidence(rec: dict) -> tuple[object | None, bool]:
    if "evidence" in rec and rec["evidence"] is not None:
        return rec["evidence"], True
    ev_path = rec.get("evidence_path")
    if isinstance(ev_path, str) and ev_path.strip():
        p = Path(ev_path)
        if not p.is_file():
            return None, True
        return json.loads(p.read_text(encoding="utf-8")), True
    return None, False


def _is_verified_target_record(
    rec: object,
    candidate_sha256: str,
    target: str,
    *,
    require_evidence: bool = False,
) -> bool:
    if not isinstance(rec, dict):
        return False
    if rec.get("target") != target or rec.get("candidate_sha256") != candidate_sha256:
        return False
    if rec.get("identity_sha256") != target_identity(candidate_sha256, target):
        return False
    if rec.get("status") != "passed" or rec.get("exit_code") != 0:
        return False
    if not _is_valid_sha256(str(rec.get("artifact_sha256") or "")):
        return False
    ev_obj, has_ev = _load_platform_evidence(rec)
    if require_evidence or has_ev:
        return not validate_platform_evidence(ev_obj, target, candidate_sha256)
    return True


def plan_target_collection(
    candidate_sha256: str,
    existing_artifacts: dict[str, dict],
    targets: tuple[str, ...] = RELEASE_TARGETS,
    cold: bool = False,
    *,
    require_evidence: bool = False,
) -> tuple[list[str], dict[str, dict]]:
    if cold:
        return list(targets), {}
    to_build: list[str] = []
    reused: dict[str, dict] = {}
    for target in targets:
        rec = existing_artifacts.get(target)
        if _is_verified_target_record(rec, candidate_sha256, target, require_evidence=require_evidence):
            reused[target] = rec
        else:
            to_build.append(target)
    return to_build, reused


def _write_json_atomic(path: Path, payload: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".targets.", suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, indent=2, sort_keys=True)
            handle.write("\n")
        os.replace(tmp_name, path)
    except BaseException:
        Path(tmp_name).unlink(missing_ok=True)
        raise


def _load_target_store(store_path: Path) -> dict[str, dict]:
    if not store_path.is_file():
        return {}
    raw = json.loads(store_path.read_text(encoding="utf-8"))
    return raw if isinstance(raw, dict) else {}


def collect_target_artifacts(
    candidate_sha256: str,
    store_path: Path,
    build_fn: Callable[[str], dict],
    targets: tuple[str, ...] = RELEASE_TARGETS,
    cold: bool = False,
    *,
    require_evidence: bool = False,
) -> dict[str, dict]:
    if not _is_valid_sha256(candidate_sha256):
        raise SystemExit("Release target collection failed: invalid candidate_sha256")
    existing = _load_target_store(store_path)
    to_build, reused = plan_target_collection(
        candidate_sha256,
        existing,
        targets=targets,
        cold=cold,
        require_evidence=require_evidence,
    )
    collected = dict(reused)
    failed: list[str] = []
    for target in to_build:
        entry = dict(build_fn(target))
        entry["target"] = target
        entry["candidate_sha256"] = candidate_sha256
        entry["identity_sha256"] = target_identity(candidate_sha256, target)
        collected[target] = entry
        _write_json_atomic(store_path, collected)
        if not _is_verified_target_record(entry, candidate_sha256, target, require_evidence=require_evidence):
            failed.append(target)
    if failed:
        raise SystemExit(f"Release target collection failed for: {', '.join(failed)}")
    return collected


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


def ensure_tag(tag: str, root: Path = ROOT) -> None:
    head = subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=root, capture_output=True, text=True, check=True
    ).stdout.strip()
    existing = subprocess.run(
        ["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag}^{{commit}}"],
        cwd=root,
        capture_output=True,
        text=True,
    )
    if existing.returncode == 0:
        existing_commit = existing.stdout.strip()
        if existing_commit != head:
            raise SystemExit(
                f"Immutable release tag {tag} already points to {existing_commit} != HEAD {head}. "
                "Bump VERSION for any binary hotfix instead of moving an existing tag."
            )
        return
    subprocess.run(["git", "tag", tag], cwd=root, check=True)


def verify_tag_matches_slsa(tag: str, slsa_path: Path, root: Path = ROOT) -> str:
    tag_commit = subprocess.run(
        ["git", "rev-parse", "-q", "--verify", f"refs/tags/{tag}^{{commit}}"],
        cwd=root,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    statement = json.loads(slsa_path.read_text(encoding="utf-8"))
    slsa_commit = (
        statement.get("predicate", {})
        .get("buildDefinition", {})
        .get("externalParameters", {})
        .get("gitCommit", "")
    )
    if slsa_commit != tag_commit:
        raise SystemExit(
            f"Tag identity mismatch: tag {tag} points to {tag_commit}, "
            f"but SLSA provenance gitCommit is {slsa_commit}"
        )
    return tag_commit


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


def partition_dirty_waves(dirty_tasks: list[str]) -> list[tuple[list[str], bool]]:
    """Group dirty gates into Taskfile-aligned parallel waves with exclusive gate-perf."""
    pending = [t for t in dirty_tasks if t != "package"]
    pending_set = set(pending)
    waves: list[tuple[list[str], bool]] = []
    assigned: set[str] = set()
    for wave_tasks, parallel in GATE_EXECUTION_WAVES:
        selected = [t for t in wave_tasks if t in pending_set]
        if selected:
            waves.append((selected, parallel and len(selected) > 1))
            assigned.update(selected)
    extras = [t for t in pending if t not in assigned]
    if extras:
        waves.insert(max(0, len(waves) - (1 if waves and waves[-1][0] == ["gate-perf"] else 0)), (extras, False))
    return waves


def run_dirty_gates(task_bin: str, plan: dict, sla: int, cold: bool = False, budget: release_budget.ReleaseBudgetTracker | None = None) -> None:
    waves = partition_dirty_waves(list(plan.get("dirty_tasks") or []))
    if not waves:
        print("Hypergraph cache hit: 0 dirty verification gates.")
        return
    total = sum(len(w) for w, _ in waves)
    mode = "cold (PRPL_NO_CACHE=1)" if cold else "hypergraph"
    print(f"Executing {total} dirty gate(s) across {len(waves)} wave(s) [{mode}].")
    env = dict(os.environ, PRPL_NO_CACHE="1") if cold else None
    extra = ["-f"] if cold else []
    for wave, parallel in waves:
        stage = "perf_policy_seal" if wave == ["gate-perf"] else "mutations_and_tests"
        wave_sla = budget.effective_stage_sla(stage, sla) if budget is not None else sla
        if parallel:
            run([task_bin, *extra, "-p", "-t", "Taskfile.yml", *wave, "--sla", str(wave_sla)], env=env)
        else:
            for task in wave:
                run([task_bin, *extra, "-t", "Taskfile.yml", task, "--sla", str(wave_sla)], env=env)


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bump", metavar="VER", help="Set root VERSION and sync all managed files first.")
    parser.add_argument("--base", help="Git base ref for hypergraph diff/affected closure.")
    parser.add_argument("--commit", metavar="MSG", help="Stage and commit working tree changes before tagging/pushing.")
    parser.add_argument(
        "--direct",
        action="store_true",
        help="Compatibility flag; enforces all gates, qualification sealing, and Git push hooks.",
    )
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


def _can_produce_missing_evidence(plan: dict) -> bool:
    if int(plan.get("hard_violations") or 0) > 0:
        return False
    dirty = set(plan.get("dirty_tasks") or [])
    return bool(dirty & EVIDENCE_PRODUCER_GATES)


def enforce_strict_gates(prpl_bin: str) -> None:
    """Fail-closed strict hypergraph gate verification after producer waves finish."""
    proc = subprocess.run([prpl_bin, "graph", "gates", "--strict"], cwd=ROOT, capture_output=True, text=True)
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip() or f"exit {proc.returncode}"
        raise SystemExit(f"Hypergraph gates failed strict post-wave check: {detail}")


def prepare_artifacts(args: argparse.Namespace, prpl_bin: str, plan: dict, tag: str, cold: bool = False) -> None:
    budget = _ACTIVE_BUDGET
    deferred_strict = not plan["gates_passed"]
    if deferred_strict and not _can_produce_missing_evidence(plan):
        raise SystemExit(
            f"Hypergraph gates failed with {plan['gate_violations']} violation(s). "
            "Fix all violations before releasing."
        )
    task_bin = resolve_task_bin(prpl_bin)
    env = dict(os.environ, PRPL_NO_CACHE="1") if cold else None
    extra = ["-f"] if cold else []
    if cold or args.force_package or plan["requires_package_rebuild"]:
        pkg_sla = budget.effective_stage_sla("package_and_rehearsal", args.sla) if budget is not None else args.sla
        run([task_bin, *extra, "-t", "Taskfile.yml", "package", "--sla", str(pkg_sla)], env=env)
    run([prpl_bin, "graph", "index"])
    run_dirty_gates(task_bin, plan, args.sla, cold=cold, budget=budget)
    refresh_derived_artifacts(args, prpl_bin, plan)
    if deferred_strict:
        enforce_strict_gates(prpl_bin)


def seal_local_qualification(receipts_arg: str | None = None) -> None:
    candidate = ROOT / "target" / "release" / "prpl"
    if not candidate.is_file():
        raise SystemExit(
            f"Cannot seal local qualification: release candidate binary missing at {candidate}"
        )
    head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
    cmd = [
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
    ]
    receipts_path = Path(receipts_arg) if receipts_arg else DEFAULT_RECEIPTS_PATH
    if receipts_path.is_file():
        cmd.extend(["--receipts", str(receipts_path)])
    run(cmd)


def push_release_refs(tag: str, direct: bool = False) -> None:
    _ = direct
    run(["git", "push", "--atomic", "origin", "main", tag])


def publish_artifacts(args: argparse.Namespace, prpl_bin: str, plan: dict, tag: str) -> None:
    maybe_commit(args.commit)
    seal_local_qualification(args.receipts)
    ensure_tag(tag)
    run([prpl_bin, "graph", "snapshot", tag], check=False)
    push_release_refs(tag)

    notes = ROOT / "dist" / tag / f"RELEASE_NOTES_{tag}.md"
    run(["python3", "-B", "scripts/release_publication.py", "publish", f"dist/{tag}", tag, str(notes)])

    if args.force_site or plan["requires_site_rebuild"]:
        if args.allow_pages_worktree or os.environ.get("PRPL_ALLOW_PAGES_WORKTREE") == "1":
            run(["bash", "scripts/publish_pages.sh", "--allow-pages-worktree"])
        else:
            print("Note: skipping gh-pages push (pass --allow-pages-worktree or PRPL_ALLOW_PAGES_WORKTREE=1).")

    publish_zenodo_if_requested(plan, args.zenodo)
    verify_live_urls(tag)


def enforce_hypergraph_policies(prpl_bin: str) -> dict:
    """Fail-closed monotonic performance, memory, security, and mutation policy gate."""
    proc = subprocess.run(
        [prpl_bin, "graph", "policy", "check", "--json"],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    if not proc.stdout.strip():
        raise SystemExit(
            f"Hypergraph policy gate failed ({proc.returncode}): {proc.stderr.strip() or 'empty output'}"
        )
    report = json.loads(proc.stdout)
    decision = str(report.get("decision") or "").lower()
    if proc.returncode != 0 or decision == "halt" or report.get("passed") is not True:
        halted = [
            f"{r.get('id', '?')}: {r.get('summary', 'halted')}"
            for r in report.get("rules", [])
            if str(r.get("decision") or "").lower() == "halt"
        ]
        detail = "\n  - ".join(halted) if halted else (proc.stderr.strip() or f"decision={decision}")
        raise SystemExit(f"Release blocked by hypergraph policy gate:\n  - {detail}")
    return report


def main(argv: list[str] | None = None) -> int:
    global _ACTIVE_BUDGET
    budget = release_budget.ReleaseBudgetTracker()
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
    print(json.dumps(plan, indent=2))
    if args.dry_run:
        if args.receipts:
            enforce_release_receipts(args.receipts, cold=cold)
        return 0 if plan["gates_passed"] else 1

    # Build candidate and run dirty/cold gates FIRST, then verify evidence receipts
    # and fail-closed monotonic hypergraph policies before publishing and sealing.
    _ACTIVE_BUDGET = budget
    try:
        prepare_artifacts(args, prpl_bin, plan, tag, cold=cold)
    finally:
        _ACTIVE_BUDGET = None
    candidate_sha = _candidate_sha256(ROOT / "target" / "release" / "prpl")
    enforce_release_receipts(args.receipts, cold=cold, candidate_sha256=candidate_sha)
    enforce_hypergraph_policies(prpl_bin)
    publish_artifacts(args, prpl_bin, plan, tag)
    print(f"Release {tag} completed cleanly ({budget.decision()}).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
