"""3-table UUID SQLite hypergraph indexing the entire PRPL codebase for query-driven gates."""

import argparse
import csv
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import re
import sqlite3
import subprocess
import sys
import time
import tomllib
import uuid

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_DB = ROOT / "target/qualification/prpl-hypergraph.sqlite"
DEFAULT_MD = ROOT / "target/delivery/unified-hypergraph-report.md"
DEFAULT_JSON = ROOT / "target/delivery/unified-hypergraph-report.json"

SCHEMA_SQL = """
CREATE TABLE IF NOT EXISTS nodes (
    id TEXT PRIMARY KEY,
    key BLOB UNIQUE NOT NULL
);

CREATE TABLE IF NOT EXISTS edges (
    id TEXT PRIMARY KEY,
    samples INTEGER NOT NULL,
    total_ns INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS incidence (
    edge_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (edge_id, position)
);

CREATE INDEX IF NOT EXISTS incidence_by_node
ON incidence(node_id, edge_id);
"""

LANG_SPECS = {
    "rust": (
        re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)"),
        re.compile(r"\b(if|else\s+if|for|while|match|&&|\|\|)\b"),
    ),
    "c11": (
        re.compile(r"^(?:static\s+|inline\s+)*[A-Za-z_][A-Za-z0-9_\s\*]*\s+([A-Za-z_][A-Za-z0-9_]*)\s*\([^;]*\)\s*\{"),
        re.compile(r"\b(if|else\s+if|for|while|case|&&|\|\|)\b"),
    ),
    "prpl": (
        re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?(?:fn|test)\s+(?:`([^`]+)`|([A-Za-z_][A-Za-z0-9_]*))"),
        re.compile(r"\b(if|else\s+if|for|while|match|and|or)\b"),
    ),
    "python": (
        re.compile(r"^\s*(?:async\s+)?def\s+([A-Za-z_][A-Za-z0-9_]*)\s*\("),
        re.compile(r"\b(if|elif|for|while|except|and|or)\b"),
    ),
    "js": (
        re.compile(r"^\s*(?:export\s+)?(?:async\s+)?function\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*\("),
        re.compile(r"\b(if|else\s+if|for|while|case|catch|&&|\|\|)\b"),
    ),
    "shell": (
        re.compile(r"^\s*(?:function\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*\(\)\s*\{"),
        re.compile(r"\b(if|elif|for|while|case)\b|&&|\|\|"),
    ),
}

LINT_PATTERNS = {
    "rust": [("rule:todo_macro", re.compile(r"\b(?:todo|unimplemented)!\s*\("))],
    "js": [("rule:js_eval", re.compile(r"\beval\s*\(")), ("rule:ts_any", re.compile(r":\s*any\b"))],
    "python": [("rule:shell_true", re.compile(r"shell\s*=\s*True"))],
}

SECURITY_PATTERNS = [
    ("rule:weak_crypto", re.compile(r"\b(?:MD5|SHA1|md5|sha1)\s*\(")),
    ("rule:secret_key", re.compile(r"(?:AKIA[0-9A-Z]{16}|-----BEGIN (?:RSA |EC )?PRIVATE KEY-----)")),
]

MUT_PATTERNS = [
    ("mut_op:boundary", re.compile(r"(?:<=|>=|<|>|==|!=)")),
    ("mut_op:cond", re.compile(r"\b(?:if|while)\b")),
    ("mut_op:return", re.compile(r"\breturn\b")),
]

ENV_READ_RE = re.compile(r"\b(?:os\.environ|os\.getenv|std::env::var|getenv)\b")
PRPL_CONTRACT_RE = re.compile(r"^\s*@(requires|ensures)\b")
SKIP_DIRS = {"target", ".git", "node_modules", "site", "dist", ".ruff_cache", "openspec"}


def uuid_v7():
    ms = int(time.time() * 1000) & ((1 << 48) - 1)
    rnd = os.urandom(10)
    b = bytearray(16)
    b[0:6] = ms.to_bytes(6, "big")
    b[6] = 0x70 | (rnd[0] & 0x0F)
    b[7] = rnd[1]
    b[8] = 0x80 | (rnd[2] & 0x3F)
    b[9:16] = rnd[3:10]
    return str(uuid.UUID(bytes=bytes(b)))


def connect(db_path):
    db_path = Path(db_path)
    db_path.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(str(db_path))
    conn.executescript(SCHEMA_SQL)
    return conn


def intern_node(conn, key):
    blob = key.encode() if isinstance(key, str) else key
    row = conn.execute("SELECT id FROM nodes WHERE key = ?", (blob,)).fetchone()
    if row is not None:
        return row[0]
    uid = uuid_v7()
    conn.execute("INSERT INTO nodes(id, key) VALUES (?, ?)", (uid, blob))
    return uid


def node_id_of(conn, key):
    blob = key.encode() if isinstance(key, str) else key
    row = conn.execute("SELECT id FROM nodes WHERE key = ?", (blob,)).fetchone()
    return row[0] if row is not None else ""


def add_hyperedge(conn, keys, *, samples=1, total_ns=0):
    node_ids = [intern_node(conn, k) for k in keys]
    eid = uuid_v7()
    conn.execute("INSERT INTO edges(id, samples, total_ns) VALUES (?, ?, ?)", (eid, samples, total_ns))
    conn.executemany(
        "INSERT INTO incidence(edge_id, node_id, position) VALUES (?, ?, ?)",
        [(eid, nid, pos) for pos, nid in enumerate(node_ids)],
    )
    return eid


def classify_lang(rel_posix):
    p = Path(rel_posix)
    ext_map = {".rs": "rust", ".c": "c11", ".h": "c11", ".prpl": "prpl", ".py": "python", ".sh": "shell"}
    if p.suffix in ext_map:
        return ext_map[p.suffix]
    if p.suffix in (".js", ".mjs", ".cjs", ".ts"):
        return "js"
    if rel_posix.startswith(".githooks/"):
        return "shell"
    return None


def owner_unit(rel_posix):
    parts = Path(rel_posix).parts
    if len(parts) >= 2 and parts[0] == "crates":
        return f"crate:{parts[1]}"
    if len(parts) >= 2 and parts[0] in ("runtime", "editors", "examples", "benchmarks", "tests", "tooling"):
        return f"unit:{parts[0]}/{parts[1]}"
    return f"unit:{parts[0]}"


def should_skip(rel_posix):
    parts = Path(rel_posix).parts
    return any(part in SKIP_DIRS for part in parts) or rel_posix.startswith("web/pkg/")


def emit_fn_edge(conn, lang, unit, rel, fn_name, cc, fn_lines):
    cc_b = "cc_bucket:over_15" if cc > 15 else "cc_bucket:ok"
    len_b = "fnlen_bucket:over_80" if fn_lines > 80 else "fnlen_bucket:ok"
    add_hyperedge(conn, ["idx:fn", f"lang:{lang}", unit, f"file:{rel}", f"fn:{fn_name}", cc_b, len_b], samples=cc)


def index_line_surfaces(conn, lang, unit, rel, fn_name, idx, line):
    for rule, pat in LINT_PATTERNS.get(lang, ()):
        if pat.search(line):
            add_hyperedge(conn, ["idx:lint", f"lang:{lang}", rule, f"file:{rel}", f"line:{idx}"])
    for rule, pat in SECURITY_PATTERNS:
        if pat.search(line):
            add_hyperedge(conn, ["idx:security", f"lang:{lang}", rule, f"file:{rel}", f"line:{idx}"])
    if ENV_READ_RE.search(line):
        add_hyperedge(conn, ["idx:env_read", f"file:{rel}", "access:env", f"line:{idx}"])
    if lang == "prpl":
        cm = PRPL_CONTRACT_RE.match(line)
        if cm:
            add_hyperedge(conn, ["idx:formal", "solver:prpl_smt", "polarity:positive", f"contract:{cm.group(1)}", f"file:{rel}", f"line:{idx}"])
    if fn_name is not None:
        for op, pat in MUT_PATTERNS:
            if pat.search(line):
                add_hyperedge(conn, ["idx:mut_site", f"lang:{lang}", unit, f"file:{rel}", f"fn:{fn_name}", op, f"line:{idx}"])


def index_source_file(conn, lang, unit, path, rel):
    fn_re, branch_re = LANG_SPECS[lang]
    lines = path.read_text(errors="replace").splitlines()
    loc_b = "loc_bucket:over_1000" if len(lines) > 1000 else "loc_bucket:ok"
    add_hyperedge(conn, ["idx:file", f"lang:{lang}", unit, f"file:{rel}", loc_b], samples=len(lines))
    fn_name, fn_start, cc = None, 0, 1
    for idx, line in enumerate(lines, 1):
        match = fn_re.match(line)
        if match:
            if fn_name is not None:
                emit_fn_edge(conn, lang, unit, rel, fn_name, cc, idx - fn_start)
            raw = next((g for g in match.groups() if g), "anon")
            fn_name, fn_start, cc = f"{raw}@{idx}", idx, 1
        elif fn_name is not None:
            cc += len(branch_re.findall(line))
        index_line_surfaces(conn, lang, unit, rel, fn_name, idx, line)
    if fn_name is not None:
        emit_fn_edge(conn, lang, unit, rel, fn_name, cc, len(lines) - fn_start + 1)


def index_doc_prose(conn, path, rel):
    in_code = False
    for idx, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
        stripped = line.strip()
        if stripped.startswith("```"):
            in_code = not in_code
            continue
        if in_code or not stripped or stripped.startswith(("#", "|", "-", "*", ">")):
            continue
        for sentence in re.split(r"[.!?]+", stripped):
            words = [w for w in sentence.split() if re.search(r"[A-Za-z]", w)]
            if words:
                bucket = "prose_bucket:over_20" if len(words) > 20 else "prose_bucket:ok"
                add_hyperedge(conn, ["idx:guide_prose", f"file:{rel}", f"line:{idx}", bucket], samples=len(words))


def read_csv_checked(path, required_headers):
    with Path(path).open(newline="") as fh:
        reader = csv.DictReader(fh)
        headers = set(reader.fieldnames or [])
        if not required_headers.issubset(headers):
            raise ValueError(f"{path}: missing required CSV headers {sorted(required_headers - headers)}")
        return list(reader)


def index_policies_and_lang_defs(conn, root):
    stride_path = root / "security/stride.toml"
    if stride_path.is_file():
        for cat, controls in tomllib.loads(stride_path.read_text()).items():
            if isinstance(controls, dict):
                for ctrl in sorted(controls):
                    add_hyperedge(conn, ["idx:stride", f"stride:{cat}", f"control:{ctrl}"])
    readers_path = root / "tooling/standards/readers.csv"
    if readers_path.is_file():
        for row in read_csv_checked(readers_path, {"source", "access", "occurrences"}):
            add_hyperedge(conn, ["idx:reviewed_reader", f"file:{row['source']}", f"access:{row['access']}"], samples=int(row["occurrences"]))
    stdlib_dir = root / "crates/prpl-stdlib/src"
    if stdlib_dir.is_dir():
        for path in sorted(stdlib_dir.glob("*.rs")):
            if path.stem not in ("lib", "mod"):
                add_hyperedge(conn, ["idx:lang_def", f"stdlib:{path.stem}", f"file:{path.relative_to(root).as_posix()}"])
    lessons_path = root / "docs/books_doc_test.lessons.toml"
    if lessons_path.is_file():
        for lesson in tomllib.loads(lessons_path.read_text()).get("lessons", []):
            add_hyperedge(conn, ["idx:lang_def", f"lesson:{lesson}"])
    inv_path = root / "tests/language/conformance/inventory.csv"
    if inv_path.is_file():
        for row in read_csv_checked(inv_path, {"source", "command", "execution"}):
            add_hyperedge(conn, ["idx:lang_def", f"conformance:{row['source']}:{row['command']}", f"file:{row['source']}"])
    index_formal_suites(conn, root)


def index_formal_suites(conn, root):
    suites = [
        ("formal/cbmc", (".c",), "solver:cbmc", "crate:prpl-backend-c11"),
        ("formal/ir-val", (".smt2", ".opt"), "solver:alive2_smt", "crate:prpl-opt"),
        ("formal/quint", (".qnt",), "solver:quint", "crate:prpl-vm"),
        ("formal/smt-alethe", (".smt2",), "solver:z3_cvc5_carcara", "crate:prpl-backend-smt"),
    ]
    for folder, exts, solver, owner in suites:
        base = root / folder
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*")):
            if path.is_file() and path.suffix in exts:
                rel = path.relative_to(root).as_posix()
                polarity = "polarity:negative" if path.name.startswith("neg_") else "polarity:positive"
                add_hyperedge(conn, ["idx:formal", solver, polarity, owner, f"file:{rel}"])


def index_whole_codebase(conn, root=ROOT):
    start = time.monotonic_ns()
    # Rebuild the static index without erasing measured release and mutation runs.
    # Preserve execution observations. Only separately authenticated checkpoints prove a detection.
    conn.execute("""
        DELETE FROM edges WHERE id NOT IN (
            SELECT i.edge_id FROM incidence i JOIN nodes n ON n.id = i.node_id
            WHERE i.position = 0 AND n.key IN (?, ?, ?)
        )
    """, (b"run:mutation_bundle", b"run:release_stage", b"run:cargo_replay"))
    conn.execute("DELETE FROM incidence WHERE edge_id NOT IN (SELECT id FROM edges)")
    conn.execute("DELETE FROM nodes WHERE id NOT IN (SELECT node_id FROM incidence)")
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version=1"], cwd=root))
    pkgs = {pkg["name"]: pkg for pkg in meta["packages"]}
    for name, pkg in sorted(pkgs.items()):
        for dep in pkg["dependencies"]:
            # Build scripts and test helpers affect the binaries that detect replacements.
            if dep["name"] in pkgs:
                add_hyperedge(conn, ["idx:dep", f"crate:{name}", f"crate:{dep['name']}"])
    for rel in sorted(subprocess.check_output(["git", "ls-files"], cwd=root, text=True).splitlines()):
        if should_skip(rel):
            continue
        path = root / rel
        if not path.is_file():
            continue
        lang = classify_lang(rel)
        if lang is not None:
            index_source_file(conn, lang, owner_unit(rel), path, rel)
        elif rel.startswith("docs/") and rel.endswith(".md"):
            index_doc_prose(conn, path, rel)
    index_policies_and_lang_defs(conn, root)
    elapsed_ns = time.monotonic_ns() - start
    add_hyperedge(conn, ["idx:profile", "op:full_index"], samples=1, total_ns=elapsed_ns)
    conn.commit()
    return elapsed_ns


def query_by_node(conn, node_key, positions, limit=None):
    joins = " ".join(
        f"JOIN incidence i{k} ON i{k}.edge_id = e.id AND i{k}.position = {p} "
        f"JOIN nodes n{k} ON n{k}.id = i{k}.node_id"
        for k, p in enumerate(positions)
    )
    cols = ", ".join(f"CAST(n{k}.key AS TEXT)" for k in range(len(positions)))
    lim = f" LIMIT {int(limit)}" if limit is not None else ""
    sql = (
        f"SELECT {cols}, e.samples, e.total_ns FROM incidence isel "
        f"JOIN edges e ON e.id = isel.edge_id {joins} "
        f"WHERE isel.node_id = ? ORDER BY e.samples DESC, e.total_ns DESC{lim}"
    )
    return conn.execute(sql, (node_id_of(conn, node_key),)).fetchall()


def query_affected(conn, changed_keys):
    if not changed_keys:
        return []
    ids = [node_id_of(conn, k) for k in changed_keys if node_id_of(conn, k)]
    if not ids:
        return []
    ph = ",".join("?" for _ in ids)
    sql = f"""
    WITH RECURSIVE affected(node_id) AS (
        SELECT id FROM nodes WHERE id IN ({ph})
        UNION
        SELECT it.node_id
        FROM affected a
        JOIN incidence ih ON ih.node_id = a.node_id
        JOIN incidence isurf ON isurf.edge_id = ih.edge_id AND isurf.position = 0
        JOIN incidence it ON it.edge_id = ih.edge_id
        WHERE (isurf.node_id = ? AND ih.position = 3 AND it.position = 2)
           OR (isurf.node_id = ? AND ih.position = 2 AND it.position = 1)
           OR (isurf.node_id = ? AND ih.position = 2 AND it.position = 1)
    )
    SELECT DISTINCT CAST(n.key AS TEXT) FROM affected a JOIN nodes n ON n.id = a.node_id ORDER BY 1
    """
    params = ids + [node_id_of(conn, "idx:file"), node_id_of(conn, "idx:dep"), node_id_of(conn, "idx:lang_def")]
    return [r[0] for r in conn.execute(sql, params).fetchall()]


def query_unreviewed_env_reads(conn):
    sql = """
    SELECT DISTINCT CAST(nf.key AS TEXT)
    FROM incidence i0
    JOIN incidence ifile ON ifile.edge_id = i0.edge_id AND ifile.position = 1
    JOIN nodes nf ON nf.id = ifile.node_id
    WHERE i0.node_id = ? AND i0.position = 0
      AND NOT EXISTS (
        SELECT 1 FROM incidence r0
        JOIN incidence rf ON rf.edge_id = r0.edge_id AND rf.position = 1
        WHERE r0.node_id = ? AND r0.position = 0 AND rf.node_id = nf.id
      )
    ORDER BY 1
    """
    return [r[0] for r in conn.execute(sql, (node_id_of(conn, "idx:env_read"), node_id_of(conn, "idx:reviewed_reader"))).fetchall()]


def query_mutation_batch_plan(conn, limit=20):
    sql = """
    SELECT CAST(nl.key AS TEXT), CAST(nu.key AS TEXT), COUNT(DISTINCT i0.edge_id) AS sites
    FROM incidence i0
    JOIN incidence il ON il.edge_id = i0.edge_id AND il.position = 1
    JOIN nodes nl ON nl.id = il.node_id
    JOIN incidence iu ON iu.edge_id = i0.edge_id AND iu.position = 2
    JOIN nodes nu ON nu.id = iu.node_id
    WHERE i0.node_id = ? AND i0.position = 0
    GROUP BY nl.id, nu.id
    ORDER BY sites DESC
    LIMIT ?
    """
    return conn.execute(sql, (node_id_of(conn, "idx:mut_site"), limit)).fetchall()


def build_unified_gates(conn):
    surfaces = conn.execute(
        "SELECT CAST(n.key AS TEXT), COUNT(e.id), SUM(e.samples), ROUND(SUM(e.total_ns)/1e9, 3) "
        "FROM incidence i JOIN nodes n ON n.id = i.node_id JOIN edges e ON e.id = i.edge_id "
        "WHERE i.position = 0 GROUP BY n.id ORDER BY 1"
    ).fetchall()
    langs = conn.execute(
        "SELECT CAST(l.key AS TEXT), COUNT(e.id), SUM(e.samples) "
        "FROM incidence i0 JOIN edges e ON e.id = i0.edge_id "
        "JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1 JOIN nodes l ON l.id = i1.node_id "
        "WHERE i0.node_id = ? AND i0.position = 0 GROUP BY l.id ORDER BY 2 DESC",
        (node_id_of(conn, "idx:file"),),
    ).fetchall()
    return {
        "total_nodes": conn.execute("SELECT COUNT(*) FROM nodes").fetchone()[0],
        "total_edges": conn.execute("SELECT COUNT(*) FROM edges").fetchone()[0],
        "languages": [{"lang": l, "files": c, "lines": s} for l, c, s in langs],
        "surfaces": [{"surface": s, "edges": c, "samples": sm, "seconds": sec} for s, c, sm, sec in surfaces],
        "lint_findings": [{"lang": l, "rule": r, "file": f, "line": ln} for l, r, f, ln, _, _ in query_by_node(conn, "idx:lint", [1, 2, 3, 4])],
        "complexity_over_15": len(query_by_node(conn, "cc_bucket:over_15", [3, 4])),
        "fn_over_80_lines": len(query_by_node(conn, "fnlen_bucket:over_80", [3, 4])),
        "files_over_1000_lines": len(query_by_node(conn, "loc_bucket:over_1000", [2, 3])),
        "prose_over_20_words": len(query_by_node(conn, "prose_bucket:over_20", [1, 2])),
        "security_findings": [{"lang": l, "rule": r, "file": f, "line": ln} for l, r, f, ln, _, _ in query_by_node(conn, "idx:security", [1, 2, 3, 4])],
        "unreviewed_env_files": query_unreviewed_env_reads(conn),
        "stride_controls": len(query_by_node(conn, "idx:stride", [1, 2])),
        "formal_by_solver": [
            {"solver": s, "polarity": p, "obligations": c}
            for s, p, c in conn.execute(
                "SELECT CAST(ns.key AS TEXT), CAST(np.key AS TEXT), COUNT(DISTINCT i0.edge_id) "
                "FROM incidence i0 "
                "JOIN incidence isv ON isv.edge_id = i0.edge_id AND isv.position = 1 JOIN nodes ns ON ns.id = isv.node_id "
                "JOIN incidence ip ON ip.edge_id = i0.edge_id AND ip.position = 2 JOIN nodes np ON np.id = ip.node_id "
                "WHERE i0.node_id = ? AND i0.position = 0 GROUP BY ns.id, np.id ORDER BY 1, 2",
                (node_id_of(conn, "idx:formal"),),
            ).fetchall()
        ],
        "mutation_batch_plan": [{"lang": l, "unit": u, "sites": n} for l, u, n in query_mutation_batch_plan(conn, 20)],
    }


def write_reports(summary, md_path, json_path):
    Path(json_path).parent.mkdir(parents=True, exist_ok=True)
    Path(json_path).write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
    lines = [
        "# PRPL Unified 3-Table UUID Hypergraph Gate Report",
        "",
        f"- **UUID Nodes:** {summary['total_nodes']} | **UUID Hyperedges:** {summary['total_edges']}",
        f"- **Lint Gate (`idx:lint`):** {len(summary['lint_findings'])} findings",
        f"- **Complexity & Guides Gate:** `cc>15`: {summary['complexity_over_15']} | `fn>80`: {summary['fn_over_80_lines']} | `file>1000`: {summary['files_over_1000_lines']} | `prose>20w`: {summary['prose_over_20_words']}",
        f"- **Security Gate:** pattern hits: {len(summary['security_findings'])} | STRIDE controls: {summary['stride_controls']} | unreviewed env-read files: {len(summary['unreviewed_env_files'])}",
        f"- **Formal Verification Gate (`idx:formal`):** {sum(r['obligations'] for r in summary['formal_by_solver'])} indexed obligations/harnesses/models",
        "",
        "## Formal Verification Surfaces (`idx:formal`)",
        "| Solver / Verifier | Polarity | Obligations / Harnesses |",
        "| --- | --- | ---: |",
        *[f"| `{r['solver']}` | `{r['polarity']}` | {r['obligations']} |" for r in summary["formal_by_solver"]],
        "",
        "## Indexed Languages (End-to-End Codebase)",
        "| Language | Files | Total Lines |",
        "| --- | ---: | ---: |",
        *[f"| `{r['lang']}` | {r['files']} | {r['lines']} |" for r in summary["languages"]],
        "",
        "## Indexed Surfaces",
        "| Surface | Hyperedges | Samples | Seconds |",
        "| --- | ---: | ---: | ---: |",
        *[f"| `{r['surface']}` | {r['edges']} | {r['samples']} | {r['seconds']} |" for r in summary["surfaces"]],
        "",
        "## Mutation Batch Plan (Top Units by Indexed Mutable Sites)",
        "| Language | Unit | Indexed Mutable Sites |",
        "| --- | --- | ---: |",
        *[f"| `{r['lang']}` | `{r['unit']}` | {r['sites']} |" for r in summary["mutation_batch_plan"]],
        "",
    ]
    Path(md_path).write_text("\n".join(lines))


def record_execution_edge(db_path, surface, subject, elapsed_ns, samples=1, status="ok"):
    """Append a real timed UUIDv7 hyperedge to the 3-table SQLite hypergraph."""
    try:
        with closing(sqlite3.connect(str(db_path), timeout=30.0)) as conn:
            conn.executescript(SCHEMA_SQL)
            with conn:
                conn.execute("BEGIN IMMEDIATE")
                add_hyperedge(conn, [surface, subject, f"status:{status}"],
                              samples=int(samples), total_ns=int(elapsed_ns))
    except (sqlite3.Error, ValueError, OverflowError) as error:
        print(f"Failed to record {surface} timing for {subject} in {db_path}: {error}", file=sys.stderr)
        raise


def crate_closure_digest(conn, package, root=ROOT):
    """Compute SHA-256 of a crate and all its transitive workspace dependencies via hypergraph CTE."""
    dep_id = node_id_of(conn, "idx:dep")
    crates = {package}
    if dep_id is not None:
        seed = node_id_of(conn, f"crate:{package}")
        if seed is not None:
            sql = """
            WITH RECURSIVE deps(nid) AS (
                SELECT ?
                UNION
                SELECT i2.node_id
                FROM deps d
                JOIN incidence i1 ON i1.node_id = d.nid AND i1.position = 1
                JOIN incidence i0 ON i0.edge_id = i1.edge_id AND i0.position = 0 AND i0.node_id = ?
                JOIN incidence i2 ON i2.edge_id = i1.edge_id AND i2.position = 2
            )
            SELECT CAST(n.key AS TEXT) FROM deps d JOIN nodes n ON n.id = d.nid
            """
            for (key,) in conn.execute(sql, (seed, dep_id)).fetchall():
                if key.startswith("crate:"):
                    crates.add(key.split(":", 1)[1])
    h = hashlib.sha256()
    for fixed in ("Cargo.toml", "Cargo.lock", f"crates/{package}/mutastic.yaml"):
        p = root / fixed
        if p.is_file():
            h.update(fixed.encode() + b"\0" + p.read_bytes() + b"\0")
    for crate in sorted(crates):
        cdir = root / "crates" / crate
        if not cdir.is_dir():
            continue
        for path in sorted(cdir.rglob("*")):
            if path.is_file() and path.suffix in (".rs", ".toml", ".c", ".h", ".yaml"):
                rel = path.relative_to(root).as_posix()
                h.update(rel.encode() + b"\0" + path.read_bytes() + b"\0")
    return h.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["index", "gates", "affected", "mut-plan", "closure"])
    parser.add_argument("--db", default=str(DEFAULT_DB))
    parser.add_argument("--md", default=str(DEFAULT_MD))
    parser.add_argument("--json", default=str(DEFAULT_JSON))
    parser.add_argument("keys", nargs="*")
    args = parser.parse_args()
    conn = connect(args.db)
    try:
        if args.command == "index":
            elapsed_ns = index_whole_codebase(conn, ROOT)
            summary = build_unified_gates(conn)
            write_reports(summary, args.md, args.json)
            print(f"Indexed {summary['total_nodes']} UUID nodes, {summary['total_edges']} edges in {elapsed_ns/1e9:.2f}s -> {args.md}")
        elif args.command == "gates":
            summary = build_unified_gates(conn)
            write_reports(summary, args.md, args.json)
            print(json.dumps(summary, indent=2, sort_keys=True))
        elif args.command == "affected":
            for key in query_affected(conn, args.keys):
                print(key)
        elif args.command == "mut-plan":
            for lang, unit, sites in query_mutation_batch_plan(conn, 50):
                print(f"{lang}\t{unit}\t{sites}")
        elif args.command == "closure":
            for pkg in args.keys:
                print(f"{pkg}\t{crate_closure_digest(conn, pkg, ROOT)}")
    finally:
        conn.close()


if __name__ == "__main__":
    main()
