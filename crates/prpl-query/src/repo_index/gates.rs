//! Unified SQL quality gate checks over the embedded 3-table hypergraph.

use super::{GateViolation, QualityGateReport, err_io, io_with_path};
use crate::loop_leak::check_loop_memory_leaks;
use crate::red_green::QueryDb;
use crate::sqlite_store::{QueryFactory, SqliteHyperGraph};
use prpl_constants::graph::{
    EDGE_IDX_C11_LOCK_IO, EDGE_IDX_CI_WORKFLOW, EDGE_IDX_ENV_READ, EDGE_IDX_FILE, EDGE_IDX_FN,
    EDGE_IDX_FORMAL, EDGE_IDX_IR_MATCH, EDGE_IDX_MUT_SITE, EDGE_IDX_STRIDE, EDGE_IDX_TEST_SPAWN,
    MAX_CYCLOMATIC_COMPLEXITY, MAX_FILE_LINES, MAX_FN_LINES, MAX_NESTING_DEPTH, OWNERSHIP_TOML_REL,
    STRIDE_TOML_REL,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::time::Instant;

/// Execute unified SQL quality gates over the embedded hypergraph.
pub fn run_quality_gates(
    store: &SqliteHyperGraph,
    root: &Path,
    compiler_digest: &str,
) -> io::Result<QualityGateReport> {
    let start = Instant::now();
    let mut violations = Vec::new();
    let vendor_paths = load_vendor_exceptions(root, &mut violations);

    check_file_lengths(store, &vendor_paths, &mut violations)?;
    check_function_complexity(store, &vendor_paths, &mut violations)?;
    check_secret_findings(store, &vendor_paths, &mut violations)?;
    check_unreviewed_env_reads(store, &vendor_paths, &mut violations)?;
    check_forbid_unsafe(root, &mut violations)?;
    check_production_loop_leaks(store, &vendor_paths, &mut violations)?;
    run_regression_gates(store, root, &mut violations)?;
    check_version_consistency(root, &mut violations);

    let (indexed_files, mutable_sites, stride_controls, formal_artifacts) =
        collect_inventory_counts(store, root, &mut violations)?;

    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let passed = violations.is_empty();
    let status = gate_report_status(indexed_files, passed);
    let gate_status = if passed { "ok" } else { "error" };
    let input_digest = QueryDb::digest_bytes(
        format!(
            "files:{indexed_files}:muts:{mutable_sites}:stride:{stride_controls}:formal:{formal_artifacts}"
        )
        .as_bytes(),
    );
    let _ = store.record_gate_run(
        "graph-gates",
        &input_digest,
        compiler_digest,
        gate_status,
        indexed_files,
        elapsed_ns,
    );

    let base_ms = elapsed_ns / 1_000_000;
    Ok(QualityGateReport {
        passed,
        status,
        files_checked: indexed_files,
        stride_controls,
        formal_artifacts,
        mutable_sites,
        violations,
        elapsed_ms: base_ms,
        base_ms,
        unified_ms: 0,
        policy_ms: 0,
    })
}

fn gate_report_status(indexed_files: u64, passed: bool) -> String {
    if indexed_files == 0 {
        "unpopulated_store"
    } else if passed {
        "ok"
    } else {
        "failed"
    }
    .to_string()
}

fn collect_inventory_counts(
    store: &SqliteHyperGraph,
    root: &Path,
    violations: &mut Vec<GateViolation>,
) -> io::Result<(u64, u64, u64, u64)> {
    let indexed_files = count_edge_kind(store, EDGE_IDX_FILE)?;
    let mutable_sites = count_edge_kind(store, EDGE_IDX_MUT_SITE)?;
    let stride_controls = count_edge_kind(store, EDGE_IDX_STRIDE)?;
    let formal_artifacts = count_edge_kind(store, EDGE_IDX_FORMAL)?;
    if indexed_files == 0 {
        violations.push(GateViolation {
            rule: "unpopulated_store".to_string(),
            subject: root.display().to_string(),
            detail: "0 files indexed; run `prpl graph index` first".to_string(),
        });
    }
    if stride_controls == 0 {
        violations.push(GateViolation {
            rule: "stride_inventory".to_string(),
            subject: STRIDE_TOML_REL.to_string(),
            detail: "zero STRIDE controls indexed".to_string(),
        });
    }
    if formal_artifacts == 0 {
        violations.push(GateViolation {
            rule: "formal_inventory".to_string(),
            subject: "formal/".to_string(),
            detail: "zero formal proof artifacts indexed".to_string(),
        });
    }
    Ok((
        indexed_files,
        mutable_sites,
        stride_controls,
        formal_artifacts,
    ))
}

fn check_file_lengths(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n1.key AS TEXT), e.samples
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'6964783a66696c65'
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i5 ON i5.edge_id = e.id AND i5.position = 5
             JOIN nodes n5 ON n5.id = i5.node_id AND n5.key = X'6c6f635f6275636b65743a6f7665725f31303030'",
        )
        .map_err(err_io)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(err_io)?;
    for row in rows {
        let (fkey, lines) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        if is_vendor_or_generated(rel, vendors) {
            continue;
        }
        violations.push(GateViolation {
            rule: "max_file_lines".to_string(),
            subject: rel.to_string(),
            detail: format!("{lines} lines > {MAX_FILE_LINES}"),
        });
    }
    Ok(())
}

fn check_function_complexity(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT), e.samples
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'6964783a6465636c5f726177'
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id
             JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3
             JOIN nodes n3 ON n3.id = i3.node_id AND n3.key = X'63635f6275636b65743a6f7665725f3135'",
        )
        .map_err(err_io)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, decl, cc) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file_ast:").unwrap_or(&fkey);
        if is_vendor_or_generated(rel, vendors)
            || (rel.starts_with("examples/") && !rel.starts_with("examples/prpl_task/"))
        {
            continue;
        }
        violations.push(GateViolation {
            rule: "max_cc".to_string(),
            subject: decl,
            detail: format!("CC={cc} > {MAX_CYCLOMATIC_COMPLEXITY}"),
        });
    }
    Ok(())
}

/// Collect heuristic brace/indent function-metric advisories (`max_cc`, `max_fn_lines`,
/// `max_nesting`) for `prpl graph triage` without duplicating `lizard`/`clippy` AST gates.
pub fn collect_heuristic_fn_advisories(
    store: &SqliteHyperGraph,
    root: &Path,
) -> io::Result<Vec<GateViolation>> {
    let mut ignored = Vec::new();
    let vendors = load_vendor_exceptions(root, &mut ignored);
    let mut advisories = Vec::new();
    check_brace_fn_buckets(store, &vendors, &mut advisories)?;
    Ok(advisories)
}

fn check_brace_fn_buckets(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt =
        QueryFactory::prepare(store.conn(), QueryFactory::SQL_BRACE_FN_VIOLATING_BUCKETS)
            .map_err(err_io)?;
    let rows = stmt
        .query_map(
            rusqlite::params![
                EDGE_IDX_FN.as_bytes(),
                b"cc_bucket:over_15".as_slice(),
                b"fnlen_bucket:over_80".as_slice(),
                b"nesting_bucket:over_4".as_slice(),
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )
        .map_err(err_io)?;
    for row in rows {
        let (fkey, fn_key, cc_b, len_b, nest_b, cc) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        if is_vendor_or_generated(rel, vendors)
            || is_test_or_example_path(rel)
            || rel.starts_with("editors/")
        {
            continue;
        }
        push_bucket_violations(&fn_key, (&cc_b, &len_b, &nest_b), cc, violations);
    }
    Ok(())
}

fn push_bucket_violations(
    fn_key: &str,
    buckets: (&str, &str, &str),
    cc: i64,
    violations: &mut Vec<GateViolation>,
) {
    let (cc_b, len_b, nest_b) = buckets;
    if cc_b == "cc_bucket:over_15" {
        violations.push(GateViolation {
            rule: "max_cc".to_string(),
            subject: fn_key.to_string(),
            detail: format!("CC={cc} > {MAX_CYCLOMATIC_COMPLEXITY}"),
        });
    }
    if len_b == "fnlen_bucket:over_80" {
        violations.push(GateViolation {
            rule: "max_fn_lines".to_string(),
            subject: fn_key.to_string(),
            detail: format!("function length > {MAX_FN_LINES} lines"),
        });
    }
    if nest_b == "nesting_bucket:over_4" {
        violations.push(GateViolation {
            rule: "max_nesting".to_string(),
            subject: fn_key.to_string(),
            detail: format!("nesting depth > {MAX_NESTING_DEPTH}"),
        });
    }
}

fn check_secret_findings(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![b"idx:security".as_slice()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, rule) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        if is_vendor_or_generated(rel, vendors)
            || fkey.contains("sec_scan.prpl")
            || fkey.contains("repo_index/")
            || is_test_or_example_path(rel)
        {
            continue;
        }
        let violation_rule = if rule.starts_with("rule:hardcoded_") {
            "secret"
        } else {
            "security_sink"
        };
        violations.push(GateViolation {
            rule: violation_rule.to_string(),
            subject: fkey,
            detail: rule,
        });
    }
    Ok(())
}

fn check_unreviewed_env_reads(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_IDX_ENV_READ.as_bytes()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, line_k) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        if is_vendor_or_generated(rel, vendors)
            || is_test_or_example_path(rel)
            || !Path::new(rel)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
            || rel.starts_with("crates/prpl-constants/")
            || rel.contains("repo_index/")
        {
            continue;
        }
        violations.push(GateViolation {
            rule: "unreviewed_env_read".to_string(),
            subject: format!("{rel}:{line_k}"),
            detail: "literal env key read outside prpl-constants".to_string(),
        });
    }
    Ok(())
}

fn check_production_loop_leaks(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    for v in check_loop_memory_leaks(store, vendors)? {
        let rel = v.subject.split(':').next().unwrap_or(&v.subject);
        let unbounded =
            v.detail.contains("loop_kind:while") || v.detail.contains("loop_kind:forever");
        if unbounded && !is_test_or_example_path(rel) {
            violations.push(v);
        }
    }
    Ok(())
}

fn run_regression_gates(
    store: &SqliteHyperGraph,
    root: &Path,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    gate_ir_wildcard_exhaustiveness(store, violations)?;
    super::gate_security_boundary_dominance(store, violations)?;
    super::gate_backend_parity_matrix(store, root, violations)?;
    super::gate_embedded_parity_and_safety(store, None, violations)?;
    gate_ci_workflow_contracts(store, violations)?;
    gate_test_spawn_raii(store, violations)?;
    gate_c11_lock_blocking_io(store, violations)?;
    super::gate_perf_telemetry_budget(store, root, violations)?;
    super::gate_requirement_closure(store, None, violations)
}

/// Gate #1: fail closed on silent `_ => {}` / `false` / `Ok(())` IR enum match fallthroughs.
pub fn gate_ir_wildcard_exhaustiveness(
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_IDX_IR_MATCH.as_bytes()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, tag) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        if is_test_or_example_path(rel) {
            continue;
        }
        if tag.ends_with(":silent_empty")
            || tag.ends_with(":silent_false")
            || tag.ends_with(":silent_ok_unit")
        {
            violations.push(GateViolation {
                rule: "ir_wildcard_exhaustiveness".to_string(),
                subject: rel.to_string(),
                detail: format!("silent IR enum wildcard fallthrough ({tag})"),
            });
        }
    }
    Ok(())
}

/// Gate #6: fail closed on GitHub Actions workflow contract violations (`ci_policy.toml`).
pub fn gate_ci_workflow_contracts(
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_IDX_CI_WORKFLOW.as_bytes()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, tag) = row.map_err(err_io)?;
        let Some(rest) = tag.strip_prefix("ci_violation:") else {
            continue;
        };
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        let mut parts = rest.splitn(4, ':');
        let rule = parts.next().unwrap_or("ci_workflow_contract");
        let _line_lbl = parts.next();
        let line_no = parts.next().unwrap_or("0");
        let detail = parts.next().unwrap_or(rest);
        violations.push(GateViolation {
            rule: rule.to_string(),
            subject: format!("{rel}:{line_no}"),
            detail: detail.to_string(),
        });
    }
    Ok(())
}

/// Gate #7a: fail closed on bare `.spawn()` subprocess calls in `tests/` lacking `ChildGuard`.
pub fn gate_test_spawn_raii(
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_IDX_TEST_SPAWN.as_bytes()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, tag) = row.map_err(err_io)?;
        if tag.ends_with(":unguarded") {
            let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
            violations.push(GateViolation {
                rule: "test_spawn_raii".to_string(),
                subject: rel.to_string(),
                detail: format!("bare Command::spawn() without ChildGuard ({tag})"),
            });
        }
    }
    Ok(())
}

/// Gate #7b: fail closed on blocking I/O calls invoked while holding `pthread_mutex_lock`.
pub fn gate_c11_lock_blocking_io(
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_IDX_C11_LOCK_IO.as_bytes()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, tag) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        violations.push(GateViolation {
            rule: "c11_lock_blocking_io".to_string(),
            subject: rel.to_string(),
            detail: format!("blocking I/O call under pthread_mutex_lock ({tag})"),
        });
    }
    Ok(())
}

fn check_forbid_unsafe(root: &Path, violations: &mut Vec<GateViolation>) -> io::Result<()> {
    let cargo_path = root.join("Cargo.toml");
    let cargo_toml =
        std::fs::read_to_string(&cargo_path).map_err(|e| io_with_path(&cargo_path, "read", e))?;
    let ws_forbids = cargo_toml.contains("unsafe_code = \"forbid\"");
    let crates_dir = root.join("crates");
    if !crates_dir.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(&crates_dir)
        .map_err(|e| io_with_path(&crates_dir, "read directory", e))?
    {
        let entry = entry.map_err(|e| io_with_path(&crates_dir, "read entry in", e))?;
        let path = entry.path().join("Cargo.toml");
        if !path.is_file() {
            continue;
        }
        let krate = entry.file_name().to_string_lossy().into_owned();
        if let Ok(raw) = std::fs::read_to_string(&path)
            && !(ws_forbids && raw.contains("[lints]\nworkspace = true"))
            && !raw.contains("unsafe_code = \"forbid\"")
        {
            violations.push(GateViolation {
                rule: "unsafe_forbid".to_string(),
                subject: format!("crates/{krate}/Cargo.toml"),
                detail: "missing workspace unsafe_code = \"forbid\"".to_string(),
            });
        }
    }
    Ok(())
}

fn count_edge_kind(store: &SqliteHyperGraph, kind: &str) -> io::Result<u64> {
    store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM incidence i JOIN nodes n ON n.id = i.node_id \
             WHERE i.position = 0 AND n.key = ?1",
            rusqlite::params![kind.as_bytes()],
            |r| r.get::<_, i64>(0),
        )
        .map(|v| u64::try_from(v).unwrap_or(0))
        .map_err(err_io)
}

fn load_vendor_exceptions(
    root: &Path,
    violations: &mut Vec<GateViolation>,
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(raw) = std::fs::read_to_string(root.join(OWNERSHIP_TOML_REL)) else {
        return map;
    };
    let Ok(doc) = raw.parse::<toml::Value>() else {
        return map;
    };
    let Some(arr) = doc
        .get("complexity")
        .and_then(|c| c.get("vendor"))
        .and_then(|v| v.as_array())
    else {
        return map;
    };
    for entry in arr {
        let Some(p) = entry
            .get("scope")
            .or_else(|| entry.get("path"))
            .and_then(|v| v.as_str())
        else {
            continue;
        };
        let sha = entry
            .get("sha256")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !sha.is_empty()
            && let Some(actual) = vendor_fingerprint(root, p)
            && actual != sha
        {
            violations.push(GateViolation {
                rule: "vendor_digest_mismatch".to_string(),
                subject: p.to_string(),
                detail: "vendor file SHA-256 does not match ownership.toml".to_string(),
            });
            continue;
        }
        map.insert(p.to_string(), sha);
    }
    map
}

fn vendor_fingerprint(root: &Path, scope: &str) -> Option<String> {
    let target = root.join(scope);
    let mut files = BTreeSet::new();
    if target.is_file() {
        files.insert(scope.to_string());
    } else if target.is_dir() {
        collect_vendor_files(root, &target, &mut files);
    } else {
        return None;
    }
    let mut digest = Sha256::new();
    for rel in files {
        let bytes = std::fs::read(root.join(&rel)).ok()?;
        let file_hash = Sha256::digest(&bytes);
        digest.update(rel.as_bytes());
        digest.update(b"\0");
        digest.update(file_hash);
    }
    Some(format!("{:x}", digest.finalize()))
}

fn collect_vendor_files(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_vendor_files(root, &path, out);
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.insert(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn is_vendor_or_generated(rel: &str, vendors: &BTreeMap<String, String>) -> bool {
    if rel.starts_with("site/") || rel.starts_with("web/pkg/") || rel.starts_with("web/vendor/") {
        return true;
    }
    vendors.keys().any(|vp| rel == vp || rel.starts_with(vp))
}

fn is_test_or_example_path(rel: &str) -> bool {
    rel.starts_with("tests/")
        || rel.contains("/tests/")
        || rel.contains("/test_")
        || rel.ends_with("_test.rs")
        || rel.ends_with("_tests.rs")
        || rel.starts_with("examples/")
        || rel.starts_with("benchmarks/")
        || rel.starts_with("scripts/")
        || rel.starts_with("tooling/")
}

/// Fail-closed check ensuring every canonical manifest matches root `VERSION`.
fn check_version_consistency(root: &Path, violations: &mut Vec<GateViolation>) {
    let Ok(raw_ver) = std::fs::read_to_string(root.join("VERSION")) else {
        return;
    };
    let ver = raw_ver.trim();
    if ver.is_empty() {
        violations.push(GateViolation {
            rule: "version_drift".to_string(),
            subject: "VERSION".to_string(),
            detail: "VERSION file is empty".to_string(),
        });
        return;
    }
    let tag = format!("v{ver}");
    let checks: [(&str, String); 11] = [
        ("Cargo.toml", format!("version = \"{ver}\"")),
        ("web/index.html", tag.clone()),
        ("editors/vscode-prpl/package.json", format!("\"{ver}\"")),
        ("packaging/apt/control", format!("Version: {ver}")),
        ("Formula/prpl.rb", format!("version \"{ver}\"")),
        (
            "packaging/winget/thecharge.prpl.yaml",
            format!("PackageVersion: {ver}"),
        ),
        ("scripts/install.sh", format!("PRPL_VERSION:-{tag}")),
        ("docs/guarantee_ledger.json", format!("\"{tag}\"")),
        (
            "examples/prpl_task/pkg.toml",
            format!("version = \"{ver}\""),
        ),
        ("examples/prpl_jq/pkg.toml", format!("version = \"{ver}\"")),
        (
            "examples/prpl_grep/pkg.toml",
            format!("version = \"{ver}\""),
        ),
    ];
    for (rel, expected) in checks {
        let path = root.join(rel);
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        if !content.contains(&expected) {
            violations.push(GateViolation {
                rule: "version_drift".to_string(),
                subject: rel.to_string(),
                detail: format!("missing `{expected}` from root VERSION={ver}"),
            });
        }
    }
}
