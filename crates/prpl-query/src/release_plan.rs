//! End-to-end hypergraph release planner backed by `SQLite` closures and gate caches.

use crate::evidence::EvidenceLevel;
use crate::repo_index::{index_repo, run_quality_gates};
use crate::sqlite_store::SqliteHyperGraph;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;
use std::process::Command;

/// Cached vs dirty decision for a single release gate task in `Taskfile.yml`.
#[derive(Debug, Clone, Serialize)]
pub struct ReleaseGatePlan {
    /// Task name from `Taskfile.yml`.
    pub task: String,
    /// `"cached"` when the hypergraph already has a passing `run:gate` edge for the exact closure.
    pub status: String,
    /// Content-addressed closure or canonical task checksum digest.
    pub closure_digest: String,
}

/// Complete hypergraph-driven release plan and provenance summary.
#[derive(Debug, Clone, Serialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct HypergraphReleasePlan {
    /// Canonical language version read from root `VERSION`.
    pub version: String,
    /// Release tag (`v<version>`).
    pub tag: String,
    /// Git base ref used to compute changed/affected files.
    pub base_ref: String,
    /// Changed files relative to `base_ref` (including uncommitted edits).
    pub changed_files: Vec<String>,
    /// Transitive affected files computed over `idx:dep` hyperedges.
    pub affected_files: Vec<String>,
    /// Whether `prpl graph gates` (including `version_drift`) passed with 0 violations.
    pub gates_passed: bool,
    /// Number of blocking hypergraph gate violations.
    pub gate_violations: usize,
    /// Tasks whose closure digest is NOT cached and must execute before release.
    pub dirty_tasks: Vec<String>,
    /// Tasks already cached in the `SQLite` hypergraph for the exact closure + compiler digest.
    pub cached_tasks: Vec<String>,
    /// Per-gate closure and cache plan.
    pub gate_plans: Vec<ReleaseGatePlan>,
    /// Whether `dist/v<version>` must be rebuilt.
    pub requires_package_rebuild: bool,
    /// Whether `site/` + `gh-pages` must be rebuilt/published.
    pub requires_site_rebuild: bool,
    /// Whether the Zenodo research paper bundle changed.
    pub requires_zenodo_publish: bool,
    /// True when hypergraph gates pass and zero release gates are dirty.
    pub ready_to_release: bool,
    /// Honest release authorization state (`"authorized"`, `"pending"`, or `"blocked"`).
    pub authorization: String,
    /// Typed 5-state evidence level (`Tested`, `Unknown`, or `Failed`; never claims mathematical `Proved` from cached/tested gates).
    pub evidence: EvidenceLevel,
}

const RELEASE_GATES: &[&str] = &[
    "package",
    "gate-standards",
    "gate-security",
    "gate-formal",
    "gate-docs-site",
    "gate-wasm-browser",
    "gate-agent-skills",
    "gate-rust",
    "gate-runtime-c11",
    "gate-conformance-examples",
    "gate-embedded-gpu-cluster",
    "gate-coverage",
    "gate-mutations",
    "gate-perf",
];

#[derive(Debug, Default, Clone)]
struct TaskInputs {
    sources: Vec<String>,
    generates: Vec<String>,
    dir: String,
}

#[derive(Debug, Deserialize)]
struct TaskReceipt {
    task: String,
    method: String,
    evidence: String,
    closure_digest: String,
    verifier_digest: String,
    env_digest: String,
    toolchain_digest: String,
    closure_inventory: Vec<String>,
    receipt_digest: String,
}

/// Compute an end-to-end hypergraph release plan from the embedded `SQLite` database.
pub fn compute_release_plan(
    store: &mut SqliteHyperGraph,
    root: &Path,
    base_ref: &str,
    compiler_digest: &str,
) -> io::Result<HypergraphReleasePlan> {
    let _ = index_repo(store, root)?;
    let gates = run_quality_gates(store, root, compiler_digest)?;
    let version = read_canonical_version(root);
    let tag = format!("v{version}");
    let changed_files = collect_changed_files(root, base_ref);
    let affected_files = store
        .query_affected(&changed_files)
        .unwrap_or_else(|_| changed_files.clone());

    let task_inputs = parse_taskfile_inputs(root, &version, &tag);
    let (gate_plans, dirty_tasks, cached_tasks) =
        plan_release_gates(store, root, &task_inputs, compiler_digest);

    let dist_sums = root.join("dist").join(&tag).join("SHA256SUMS.txt");
    let requires_package_rebuild =
        !dist_sums.is_file() || dirty_tasks.iter().any(|t| t == "package");
    let requires_site_rebuild = touches_prefix(
        &changed_files,
        &affected_files,
        &[
            "site/",
            "web/",
            "docs/",
            "examples/",
            "scripts/site",
            "scripts/build_pages.py",
            "VERSION",
        ],
    );
    let requires_zenodo_publish =
        touches_prefix(&changed_files, &[], &["docs/research/hypergraph-vectors/"]);
    let ready_to_release = gates.passed && dirty_tasks.is_empty() && !requires_package_rebuild;
    let (authorization, evidence) =
        classify_release_evidence(gates.passed, ready_to_release, !cached_tasks.is_empty());

    Ok(HypergraphReleasePlan {
        version,
        tag,
        base_ref: base_ref.to_string(),
        changed_files,
        affected_files,
        gates_passed: gates.passed,
        gate_violations: gates.violations.len(),
        dirty_tasks,
        cached_tasks,
        gate_plans,
        requires_package_rebuild,
        requires_site_rebuild,
        requires_zenodo_publish,
        ready_to_release,
        authorization: authorization.to_string(),
        evidence,
    })
}

fn plan_release_gates(
    store: &SqliteHyperGraph,
    root: &Path,
    task_inputs: &BTreeMap<String, TaskInputs>,
    compiler_digest: &str,
) -> (Vec<ReleaseGatePlan>, Vec<String>, Vec<String>) {
    let mut gate_plans = Vec::with_capacity(RELEASE_GATES.len());
    let mut dirty_tasks = Vec::new();
    let mut cached_tasks = Vec::new();
    for &task in RELEASE_GATES {
        let inputs = task_inputs.get(task).cloned().unwrap_or_default();
        let (is_cached, digest) = evaluate_gate_cache(store, root, task, &inputs, compiler_digest);
        let status = if is_cached { "cached" } else { "dirty" };
        if is_cached {
            cached_tasks.push(task.to_string());
        } else {
            dirty_tasks.push(task.to_string());
        }
        gate_plans.push(ReleaseGatePlan {
            task: task.to_string(),
            status: status.to_string(),
            closure_digest: digest,
        });
    }
    (gate_plans, dirty_tasks, cached_tasks)
}

const fn classify_release_evidence(
    gates_passed: bool,
    ready_to_release: bool,
    any_cached: bool,
) -> (&'static str, EvidenceLevel) {
    if !gates_passed {
        ("blocked", EvidenceLevel::Failed)
    } else if ready_to_release {
        ("authorized", EvidenceLevel::Tested)
    } else if any_cached {
        ("pending", EvidenceLevel::Tested)
    } else {
        ("pending", EvidenceLevel::Unknown)
    }
}

fn evaluate_gate_cache(
    store: &SqliteHyperGraph,
    root: &Path,
    task: &str,
    inputs: &TaskInputs,
    compiler_digest: &str,
) -> (bool, String) {
    if inputs.sources.is_empty() {
        return (false, String::new());
    }
    let resolved_sources: Vec<String> = inputs
        .sources
        .iter()
        .map(|s| resolve_source_path(s, &inputs.dir))
        .collect();
    let raw_closure =
        SqliteHyperGraph::paths_closure_digest(root, &resolved_sources).unwrap_or_default();
    if raw_closure.is_empty() {
        return (false, String::new());
    }
    if let Some(canonical_digest) =
        verify_prpl_task_receipt(store, root, task, inputs, &raw_closure, compiler_digest)
    {
        return (true, canonical_digest);
    }
    let raw_cached = store
        .check_gate_cached(task, &raw_closure, compiler_digest)
        .ok()
        .flatten()
        .is_some();
    (raw_cached, raw_closure)
}

fn verify_prpl_task_receipt(
    store: &SqliteHyperGraph,
    root: &Path,
    task: &str,
    inputs: &TaskInputs,
    raw_closure: &str,
    compiler_digest: &str,
) -> Option<String> {
    let receipt_path = root
        .join(".task")
        .join("receipts")
        .join(format!("{}.json", sha256_hex(task.as_bytes())));
    let raw = std::fs::read_to_string(receipt_path).ok()?;
    let receipt: TaskReceipt = serde_json::from_str(&raw).ok()?;
    if receipt.task != task
        || receipt.method != "hypergraph"
        || !matches!(receipt.evidence.as_str(), "tested" | "proved")
        || receipt.toolchain_digest != compiler_digest
        || receipt.receipt_digest != receipt_canonical_digest(&receipt)?
    {
        return None;
    }
    let base_sum = canonical_task_checksum(
        &receipt.verifier_digest,
        raw_closure,
        &inputs.dir,
        &receipt.env_digest,
        &receipt.toolchain_digest,
    )?;
    let expected_sum = apply_generates_products(&base_sum, root, &inputs.generates, &inputs.dir)?;
    if receipt.closure_digest != expected_sum {
        return None;
    }
    store
        .check_gate_cached(task, &receipt.closure_digest, compiler_digest)
        .ok()
        .flatten()?;
    Some(receipt.closure_digest)
}

fn receipt_canonical_digest(r: &TaskReceipt) -> Option<String> {
    let inv = serde_json::to_string(&r.closure_inventory).ok()?;
    let payload = serde_json::to_string(&[
        r.task.as_str(),
        r.method.as_str(),
        r.evidence.as_str(),
        r.closure_digest.as_str(),
        r.verifier_digest.as_str(),
        r.env_digest.as_str(),
        r.toolchain_digest.as_str(),
        inv.as_str(),
    ])
    .ok()?;
    Some(sha256_hex(payload.as_bytes()))
}

fn canonical_task_checksum(
    verifier_digest: &str,
    closure: &str,
    dir: &str,
    env_digest: &str,
    toolchain_digest: &str,
) -> Option<String> {
    let payload =
        serde_json::to_string(&[verifier_digest, closure, dir, env_digest, toolchain_digest])
            .ok()?;
    Some(sha256_hex(payload.as_bytes()))
}

fn apply_generates_products(
    base_sum: &str,
    root: &Path,
    generates: &[String],
    dir: &str,
) -> Option<String> {
    if generates.is_empty() {
        return Some(base_sum.to_string());
    }
    let mut hashes = Vec::with_capacity(generates.len());
    for g in generates {
        let rel = resolve_source_path(g, dir);
        hashes.push(hash_source_path(root, &rel)?);
    }
    let products = sha256_hex(serde_json::to_string(&hashes).ok()?.as_bytes());
    Some(sha256_hex(format!("{base_sum}:{products}").as_bytes()))
}

fn hash_source_path(root: &Path, rel: &str) -> Option<String> {
    let full = root.join(rel);
    if full.is_file() {
        let bytes = std::fs::read(&full).ok()?;
        return Some(format!("{rel}:{}", sha256_hex(&bytes)));
    }
    if full.is_dir() {
        let mut files = BTreeSet::new();
        collect_walk_files(&full, root, &mut files)?;
        let mut items = Vec::with_capacity(files.len());
        for f in files {
            let bytes = std::fs::read(root.join(&f)).ok()?;
            items.push(format!("{f}:{}", sha256_hex(&bytes)));
        }
        let dir_hash = sha256_hex(serde_json::to_string(&items).ok()?.as_bytes());
        return Some(format!("{rel}:{dir_hash}"));
    }
    None
}

fn collect_walk_files(dir: &Path, root: &Path, out: &mut BTreeSet<String>) -> Option<()> {
    for entry in std::fs::read_dir(dir).ok()? {
        let path = entry.ok()?.path();
        if path.is_dir() {
            collect_walk_files(&path, root, out)?;
        } else if path.is_file() {
            let rel = path.strip_prefix(root).ok()?;
            out.insert(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    Some(())
}

fn resolve_source_path(input: &str, dir: &str) -> String {
    if !dir.is_empty() && !input.starts_with('/') {
        format!("{dir}/{input}")
    } else {
        input.to_string()
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read_canonical_version(root: &Path) -> String {
    if let Ok(raw) = std::fs::read_to_string(root.join("VERSION")) {
        let v = raw.trim();
        if !v.is_empty() {
            return v.to_string();
        }
    }
    "0.0.0".to_string()
}

fn collect_changed_files(root: &Path, base_ref: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    if let Ok(out) = Command::new("git")
        .args(["diff", "--name-only", &format!("{base_ref}..HEAD")])
        .current_dir(root)
        .output()
        && out.status.success()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                set.insert(trimmed.to_string());
            }
        }
    }
    if let Ok(out) = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(root)
        .output()
        && out.status.success()
    {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.len() > 3 {
                let rel = line[3..].trim();
                if !rel.is_empty() {
                    set.insert(rel.to_string());
                }
            }
        }
    }
    set.into_iter().collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskListSection {
    None,
    Sources,
    Generates,
}

fn parse_taskfile_inputs(root: &Path, version: &str, tag: &str) -> BTreeMap<String, TaskInputs> {
    let mut map: BTreeMap<String, TaskInputs> = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(root.join("Taskfile.yml")) else {
        return map;
    };
    let mut current_task: Option<String> = None;
    let mut section = TaskListSection::None;
    for line in text.lines() {
        if line.starts_with("  ") && !line.starts_with("   ") && line.trim_end().ends_with(':') {
            let name = line.trim().trim_end_matches(':').to_string();
            current_task = Some(name);
            section = TaskListSection::None;
            continue;
        }
        let Some(task) = current_task.as_deref() else {
            continue;
        };
        section = parse_taskfile_line(
            line,
            section,
            map.entry(task.to_string()).or_default(),
            version,
            tag,
        );
    }
    map
}

fn parse_taskfile_line(
    line: &str,
    section: TaskListSection,
    entry: &mut TaskInputs,
    version: &str,
    tag: &str,
) -> TaskListSection {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix("sources:") {
        return parse_list_header(
            rest,
            TaskListSection::Sources,
            &mut entry.sources,
            version,
            tag,
        );
    }
    if let Some(rest) = trimmed.strip_prefix("generates:") {
        return parse_list_header(
            rest,
            TaskListSection::Generates,
            &mut entry.generates,
            version,
            tag,
        );
    }
    if let Some(rest) = trimmed.strip_prefix("dir:") {
        entry.dir = expand_task_scalar(rest, version, tag);
        return TaskListSection::None;
    }
    if section != TaskListSection::None {
        if let Some(item) = line.strip_prefix("      - ") {
            let val = expand_task_scalar(item, version, tag);
            if section == TaskListSection::Sources {
                entry.sources.push(val);
            } else {
                entry.generates.push(val);
            }
            return section;
        }
        if !trimmed.is_empty() {
            return TaskListSection::None;
        }
    }
    section
}

fn parse_list_header(
    rest: &str,
    kind: TaskListSection,
    out: &mut Vec<String>,
    version: &str,
    tag: &str,
) -> TaskListSection {
    let rest = rest.trim();
    if let Some(inner) = rest.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        for part in inner.split(',') {
            let val = expand_task_scalar(part, version, tag);
            if !val.is_empty() {
                out.push(val);
            }
        }
        return TaskListSection::None;
    }
    kind
}

fn expand_task_scalar(raw: &str, version: &str, tag: &str) -> String {
    let s = raw.trim();
    let unquoted = s
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .or_else(|| s.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
        .unwrap_or(s);
    unquoted
        .replace("{{.VERSION}}", version)
        .replace("{{.TAG}}", tag)
}

fn touches_prefix(changed: &[String], affected: &[String], prefixes: &[&str]) -> bool {
    changed
        .iter()
        .chain(affected.iter())
        .any(|p| prefixes.iter().any(|pref| p.starts_with(pref)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_taskfile_inputs_extracts_gate_sources_and_generates() {
        let dir = std::env::temp_dir().join(format!("prpl_rp_{}", crate::uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Taskfile.yml"),
            "tasks:\n  package:\n    dir: sub\n    sources:\n      - VERSION\n\n      - Cargo.toml\n    generates:\n      - \"dist/{{.TAG}}/SHA256SUMS.txt\"\n      - 'dist/{{.VERSION}}/notes.txt'\n  gate-formal:\n    sources: [input.txt, ]\n    cmds:\n      - echo ok\n",
        )
        .unwrap();
        let parsed = parse_taskfile_inputs(&dir, "1.2.3", "v1.2.3");
        let pkg = parsed.get("package").unwrap();
        assert_eq!(pkg.dir, "sub");
        assert_eq!(
            pkg.sources,
            vec!["VERSION".to_string(), "Cargo.toml".to_string()]
        );
        assert_eq!(
            pkg.generates,
            vec![
                "dist/v1.2.3/SHA256SUMS.txt".to_string(),
                "dist/1.2.3/notes.txt".to_string()
            ]
        );
        assert_eq!(
            parsed.get("gate-formal").unwrap().sources,
            vec!["input.txt".to_string()]
        );
        assert_eq!(resolve_source_path("a.txt", "sub"), "sub/a.txt");
        assert_eq!(resolve_source_path("/abs.txt", "sub"), "/abs.txt");
        assert_eq!(resolve_source_path("a.txt", ""), "a.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hash_source_path_hashes_files_and_nested_directories_deterministically() {
        let dir = std::env::temp_dir().join(format!("prpl_hsp_{}", crate::uuid_v7()));
        std::fs::create_dir_all(dir.join("out/nested")).unwrap();
        std::fs::write(dir.join("out/a.txt"), "alpha").unwrap();
        std::fs::write(dir.join("out/nested/b.txt"), "beta").unwrap();

        let h1 = hash_source_path(&dir, "out").unwrap();
        let expected_items = vec![
            format!("out/a.txt:{}", sha256_hex(b"alpha")),
            format!("out/nested/b.txt:{}", sha256_hex(b"beta")),
        ];
        let expected = format!(
            "out:{}",
            sha256_hex(serde_json::to_string(&expected_items).unwrap().as_bytes())
        );
        assert_eq!(h1, expected);
        assert!(hash_source_path(&dir, "missing_path").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn touches_prefix_matches_changed_and_affected() {
        assert!(touches_prefix(&["docs/a.md".into()], &[], &["docs/"]));
        assert!(touches_prefix(&[], &["web/index.html".into()], &["web/"]));
        assert!(!touches_prefix(&["README.md".into()], &[], &["crates/"]));
    }
}
