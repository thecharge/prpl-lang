#!/usr/bin/env python3
"""Mutation inventory and timing ledger for PRPL workspace crates (Item 05).

Reads workspace members from Cargo.toml, mutastic JSON reports from
target/qualification/mutastic/*.json, and read-only v_mutants rows from
target/qualification/prpl-hypergraph.sqlite.

Guarantees:
- Keeps killed, survived, uncovered (NoCoverage), ignored, invalid
  (CompileError/RuntimeError), and timeout strictly separate.
- NEVER counts timeouts as kills.
- NEVER averages weak crates into a passing global score.
- Inspects src/ for any zero-mutant crate and records a machine-verified
  justification (pure types/re-exports vs missing instrumentation).
"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path
import re
import sqlite3
import sys
import tomllib
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_MUTASTIC_DIR = "target/qualification/mutastic"
DEFAULT_SQLITE_DB = "target/qualification/prpl-hypergraph.sqlite"
DEFAULT_MIN_SCORE = 80.0
DEFAULT_TOP_SLOWEST = 20

STATUS_BUCKETS: dict[str, str] = {
    "Killed": "killed",
    "Survived": "survived",
    "NoCoverage": "uncovered",
    "Ignored": "ignored",
    "CompileError": "invalid",
    "RuntimeError": "invalid",
    "Invalid": "invalid",
    "Timeout": "timeout",
}

FN_DEF_RE = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+[A-Za-z_]\w*"
)
TYPE_ITEM_RE = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum|type|const|static|trait|use)\b"
)


@dataclass(frozen=True)
class ZeroMutantAudit:
    status: str
    justified: bool
    prod_rs_files: int
    prod_loc: int
    executable_fn_count: int
    type_or_reexport_items: int
    reason: str


@dataclass(frozen=True)
class SlowMutant:
    crate: str
    file: str
    mutant_id: str
    mutator: str
    method: str
    line: int
    status: str
    duration_ms: int


def load_workspace_crates(root: Path) -> list[str]:
    """Return sorted workspace crate directory names from root Cargo.toml."""
    cargo_toml = root / "Cargo.toml"
    with cargo_toml.open("rb") as handle:
        data = tomllib.load(handle)
    members = data.get("workspace", {}).get("members", [])
    crates = [Path(m).name for m in members if str(m).startswith("crates/")]
    return sorted(crates)


def load_sqlite_v_mutants(db_path: Path) -> dict[str, dict[str, Any]]:
    """Read v_mutants strictly read-only when the SQLite database exists."""
    if not db_path.is_file():
        return {}
    uri = f"file:{db_path.resolve()}?mode=ro"
    con = sqlite3.connect(uri, uri=True)
    try:
        rows = con.execute(
            "SELECT crate_name, closure_digest, status, killed, survived, kill_pct, is_fresh "
            "FROM v_mutants ORDER BY crate_name"
        ).fetchall()
    except sqlite3.Error:
        return {}
    finally:
        con.close()
    return {
        row[0]: {
            "closure_digest": row[1],
            "status": row[2],
            "killed": int(row[3]),
            "survived": int(row[4]),
            "kill_pct": int(row[5]),
            "is_fresh": bool(row[6]),
        }
        for row in rows
    }


def _is_test_rs_file(path: Path) -> bool:
    name = path.name
    return name.endswith("_tests.rs") or name.endswith("_test.rs") or name == "tests.rs"


def _strip_prod_lines(text: str) -> list[str]:
    """Return non-empty, non-comment production lines, skipping #[cfg(test)] items."""
    out: list[str] = []
    pending_cfg_test = False
    skip_brace_depth = 0
    for raw in text.splitlines():
        stripped = raw.strip()
        if not stripped or stripped.startswith("//"):
            continue
        if skip_brace_depth > 0:
            skip_brace_depth += stripped.count("{") - stripped.count("}")
            continue
        if pending_cfg_test:
            pending_cfg_test = False
            if "{" in stripped:
                skip_brace_depth = max(0, stripped.count("{") - stripped.count("}"))
            continue
        if stripped.startswith("#[cfg(test)]"):
            pending_cfg_test = True
            continue
        out.append(stripped)
    return out


def _count_executable_fns(lines: list[str]) -> int:
    """Count function definitions that have an implementation body (not trait `;` decls)."""
    count = 0
    for idx, line in enumerate(lines):
        if not FN_DEF_RE.match(line):
            continue
        window = " ".join(lines[idx : idx + 24])
        brace = window.find("{")
        semi = window.find(";")
        if brace != -1 and (semi == -1 or brace < semi):
            count += 1
    return count


def audit_zero_mutant_crate(
    root: Path, crate_name: str, report_missing: bool, initial_run_ms: int
) -> ZeroMutantAudit:
    """Inspect crates/<crate>/src to classify why a crate produced zero mutants."""
    src_dir = root / "crates" / crate_name / "src"
    rs_files = sorted(
        p for p in src_dir.rglob("*.rs") if not _is_test_rs_file(p)
    ) if src_dir.is_dir() else []

    prod_loc = 0
    exec_fns = 0
    type_items = 0
    for rs_file in rs_files:
        lines = _strip_prod_lines(rs_file.read_text(encoding="utf-8", errors="replace"))
        prod_loc += len(lines)
        exec_fns += _count_executable_fns(lines)
        type_items += sum(1 for ln in lines if TYPE_ITEM_RE.match(ln))

    if report_missing:
        return ZeroMutantAudit(
            status="missing_report",
            justified=False,
            prod_rs_files=len(rs_files),
            prod_loc=prod_loc,
            executable_fn_count=exec_fns,
            type_or_reexport_items=type_items,
            reason=f"no mutastic JSON report found ({exec_fns} executable fn(s) in {len(rs_files)} src file(s))",
        )
    if exec_fns == 0 and (type_items > 0 or prod_loc == 0):
        return ZeroMutantAudit(
            status="justified_pure_types_or_reexports",
            justified=True,
            prod_rs_files=len(rs_files),
            prod_loc=prod_loc,
            executable_fn_count=0,
            type_or_reexport_items=type_items,
            reason=f"pure types/constants/re-exports ({type_items} declarations, 0 executable fns)",
        )
    return ZeroMutantAudit(
        status="missing_instrumentation",
        justified=False,
        prod_rs_files=len(rs_files),
        prod_loc=prod_loc,
        executable_fn_count=exec_fns,
        type_or_reexport_items=type_items,
        reason=(
            f"{exec_fns} executable fn(s) across {len(rs_files)} src file(s) produced 0 mutants "
            f"(initialRun={initial_run_ms}ms)"
        ),
    )


def _empty_counts() -> dict[str, int]:
    return {
        "killed": 0,
        "survived": 0,
        "uncovered": 0,
        "ignored": 0,
        "invalid": 0,
        "timeout": 0,
        "other": 0,
    }


def _collect_mutants_from_report(
    crate_name: str, report: dict[str, Any]
) -> tuple[dict[str, int], int, int, list[SlowMutant]]:
    """Aggregate strict outcome buckets and per-mutant durations from one mutastic JSON."""
    counts = _empty_counts()
    summed_ms = 0
    max_ms = 0
    slow: list[SlowMutant] = []
    for file_path, file_data in sorted(report.get("files", {}).items()):
        for mutant in file_data.get("mutants", []):
            raw_status = str(mutant.get("status", "Other"))
            bucket = STATUS_BUCKETS.get(raw_status, "other")
            counts[bucket] += 1
            dur = max(0, int(mutant.get("duration") or 0))
            summed_ms += dur
            if dur > max_ms:
                max_ms = dur
            if dur > 0:
                loc = mutant.get("location", {}).get("start", {})
                method = str(mutant.get("mutastic", {}).get("method", ""))
                slow.append(
                    SlowMutant(
                        crate=crate_name,
                        file=file_path,
                        mutant_id=str(mutant.get("id", "")),
                        mutator=str(mutant.get("mutatorName", "")),
                        method=method,
                        line=int(loc.get("line", 0)),
                        status=raw_status,
                        duration_ms=dur,
                    )
                )
    return counts, summed_ms, max_ms, slow


def _compute_scores(counts: dict[str, int]) -> tuple[float | None, float | None]:
    """Return (strict_kill_pct, covered_kill_pct) without EVER counting timeouts as kills."""
    strict_denom = counts["killed"] + counts["survived"] + counts["uncovered"] + counts["timeout"]
    covered_denom = counts["killed"] + counts["survived"] + counts["timeout"]
    strict_pct = round((counts["killed"] * 100.0) / strict_denom, 2) if strict_denom > 0 else None
    covered_pct = (
        round((counts["killed"] * 100.0) / covered_denom, 2) if covered_denom > 0 else None
    )
    return strict_pct, covered_pct


def _evaluate_crate_entry(
    root: Path,
    crate_name: str,
    mutastic_dir: Path,
    sqlite_row: dict[str, Any] | None,
    min_score: float,
) -> tuple[dict[str, Any], list[SlowMutant], str | None]:
    """Build one crate's ledger record, slow mutants list, and optional failure reason."""
    report_path = mutastic_dir / f"{crate_name}.json"
    if not report_path.is_file():
        audit = audit_zero_mutant_crate(root, crate_name, report_missing=True, initial_run_ms=0)
        entry = {
            "crate": crate_name,
            "report_present": False,
            "report_path": str(report_path),
            "counts": _empty_counts(),
            "total_mutants": 0,
            "strict_kill_pct": None,
            "covered_kill_pct": None,
            "timing_ms": {
                "setup": 0,
                "initial_run": 0,
                "mutation_wall": 0,
                "summed_mutant_duration": 0,
                "max_mutant_duration": 0,
            },
            "zero_mutant_audit": asdict(audit),
            "sqlite_v_mutants": sqlite_row,
            "passes_gate": False,
        }
        return entry, [], f"{crate_name}: {audit.reason}"

    report = json.loads(report_path.read_text(encoding="utf-8"))
    perf = report.get("performance", {})
    counts, summed_ms, max_ms, slow = _collect_mutants_from_report(crate_name, report)
    total = sum(counts.values())
    strict_pct, covered_pct = _compute_scores(counts)
    initial_run_ms = int(perf.get("initialRun") or 0)
    audit_obj = (
        audit_zero_mutant_crate(root, crate_name, False, initial_run_ms) if total == 0 else None
    )

    passes, failure = _judge_crate(crate_name, total, strict_pct, min_score, audit_obj)
    entry = {
        "crate": crate_name,
        "report_present": True,
        "report_path": str(report_path),
        "counts": counts,
        "total_mutants": total,
        "strict_kill_pct": strict_pct,
        "covered_kill_pct": covered_pct,
        "timing_ms": {
            "setup": int(perf.get("setup") or 0),
            "initial_run": initial_run_ms,
            "mutation_wall": int(perf.get("mutation") or 0),
            "summed_mutant_duration": summed_ms,
            "max_mutant_duration": max_ms,
        },
        "zero_mutant_audit": asdict(audit_obj) if audit_obj is not None else None,
        "sqlite_v_mutants": sqlite_row,
        "passes_gate": passes,
    }
    return entry, slow, failure


def _judge_crate(
    crate_name: str,
    total: int,
    strict_pct: float | None,
    min_score: float,
    audit: ZeroMutantAudit | None,
) -> tuple[bool, str | None]:
    if total == 0:
        if audit is not None and audit.justified:
            return True, None
        reason = audit.reason if audit is not None else "0 mutants without justification"
        return False, f"{crate_name}: {reason}"
    if strict_pct is None:
        return False, f"{crate_name}: 0 evaluable mutants (all ignored/invalid)"
    if strict_pct < min_score:
        return False, f"{crate_name}: strict_kill_pct {strict_pct:.2f}% < {min_score:.2f}%"
    return True, None


def build_ledger(
    root: Path,
    mutastic_dir: Path,
    sqlite_db: Path,
    min_score: float = DEFAULT_MIN_SCORE,
    top_slowest: int = DEFAULT_TOP_SLOWEST,
) -> dict[str, Any]:
    """Assemble the complete mutation inventory and timing ledger."""
    crates = load_workspace_crates(root)
    sqlite_map = load_sqlite_v_mutants(sqlite_db)

    entries: list[dict[str, Any]] = []
    all_slow: list[SlowMutant] = []
    failures: list[str] = []
    totals = _empty_counts()
    total_summed_ms = 0
    total_wall_ms = 0

    for crate_name in crates:
        entry, slow, failure = _evaluate_crate_entry(
            root, crate_name, mutastic_dir, sqlite_map.get(crate_name), min_score
        )
        entries.append(entry)
        all_slow.extend(slow)
        if failure is not None:
            failures.append(failure)
        for key in totals:
            totals[key] += entry["counts"][key]
        total_summed_ms += entry["timing_ms"]["summed_mutant_duration"]
        total_wall_ms += entry["timing_ms"]["mutation_wall"]

    all_slow.sort(key=lambda m: (-m.duration_ms, m.crate, m.file, m.line, m.mutant_id))
    passing_crates = sum(1 for e in entries if e["passes_gate"])
    missing_reports = sum(1 for e in entries if not e["report_present"])
    zero_mutant_crates = sum(1 for e in entries if e["report_present"] and e["total_mutants"] == 0)

    return {
        "schema_version": 1,
        "min_score_pct": min_score,
        "summary": {
            "total_workspace_crates": len(entries),
            "crates_with_reports": len(entries) - missing_reports,
            "crates_missing_reports": missing_reports,
            "crates_zero_mutants": zero_mutant_crates,
            "crates_passing_gate": passing_crates,
            "crates_failing_gate": len(entries) - passing_crates,
            "all_crates_pass": len(failures) == 0,
            "totals": totals,
            "total_mutants": sum(totals.values()),
            "total_summed_mutant_duration_ms": total_summed_ms,
            "total_mutastic_wall_ms": total_wall_ms,
        },
        "failures": failures,
        "crates": entries,
        "top_slowest_mutants": [asdict(m) for m in all_slow[: max(0, top_slowest)]],
    }


def format_human_summary(ledger: dict[str, Any]) -> str:
    """Render a concise human-readable ledger table."""
    s = ledger["summary"]
    t = s["totals"]
    lines = [
        "PRPL Mutation Inventory & Timing Ledger",
        f"Crates: {s['total_workspace_crates']} total | "
        f"{s['crates_with_reports']} with reports | "
        f"{s['crates_missing_reports']} missing | "
        f"{s['crates_zero_mutants']} zero-mutant | "
        f"{s['crates_passing_gate']} pass / {s['crates_failing_gate']} fail "
        f"(min {ledger['min_score_pct']:.1f}%)",
        f"Totals: killed={t['killed']} survived={t['survived']} uncovered={t['uncovered']} "
        f"timeout={t['timeout']} ignored={t['ignored']} invalid={t['invalid']} other={t['other']}",
        f"Timing: summed_mutant={s['total_summed_mutant_duration_ms'] / 1000.0:.1f}s | "
        f"mutastic_wall={s['total_mutastic_wall_ms'] / 1000.0:.1f}s",
        "",
        f"{'Crate':25s} {'Kill%':>7s} {'Kill':>5s} {'Surv':>5s} {'NoCov':>5s} "
        f"{'T/O':>4s} {'Ign':>4s} {'Inv':>4s} {'Sum(s)':>8s} {'Gate':>5s}",
    ]
    for e in ledger["crates"]:
        c = e["counts"]
        pct = f"{e['strict_kill_pct']:6.2f}%" if e["strict_kill_pct"] is not None else "   N/A "
        sum_s = e["timing_ms"]["summed_mutant_duration"] / 1000.0
        gate = "PASS" if e["passes_gate"] else "FAIL"
        lines.append(
            f"{e['crate']:25s} {pct:>7s} {c['killed']:5d} {c['survived']:5d} "
            f"{c['uncovered']:5d} {c['timeout']:4d} {c['ignored']:4d} {c['invalid']:4d} "
            f"{sum_s:8.1f} {gate:>5s}"
        )
    if ledger["failures"]:
        lines.append("")
        lines.append(f"Failures ({len(ledger['failures'])}):")
        lines.extend(f"  - {msg}" for msg in ledger["failures"])
    return "\n".join(lines)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="PRPL mutation inventory and timing ledger.")
    parser.add_argument("--root", type=Path, default=ROOT, help="Workspace root directory.")
    parser.add_argument(
        "--mutastic-dir",
        type=Path,
        default=None,
        help="Directory containing per-crate mutastic JSON reports.",
    )
    parser.add_argument(
        "--sqlite-db",
        type=Path,
        default=None,
        help="Read-only path to prpl-hypergraph.sqlite.",
    )
    parser.add_argument(
        "--min-score",
        type=float,
        default=DEFAULT_MIN_SCORE,
        help="Minimum strict kill percentage per crate (default: 80.0).",
    )
    parser.add_argument(
        "--top-slowest",
        type=int,
        default=DEFAULT_TOP_SLOWEST,
        help="Number of slowest mutants to record (default: 20).",
    )
    parser.add_argument(
        "--json-out",
        type=Path,
        default=None,
        help="Optional path to write machine-readable JSON ledger.",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Exit non-zero if any workspace crate is missing, unjustified zero-mutant, or below min-score.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    root = args.root.resolve()
    mutastic_dir = args.mutastic_dir or (root / DEFAULT_MUTASTIC_DIR)
    sqlite_db = args.sqlite_db or (root / DEFAULT_SQLITE_DB)
    ledger = build_ledger(
        root=root,
        mutastic_dir=mutastic_dir,
        sqlite_db=sqlite_db,
        min_score=args.min_score,
        top_slowest=args.top_slowest,
    )
    if args.json_out is not None:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(json.dumps(ledger, indent=2) + "\n", encoding="utf-8")
    print(format_human_summary(ledger))
    if args.check and not ledger["summary"]["all_crates_pass"]:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
