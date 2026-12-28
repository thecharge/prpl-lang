//! End-to-end hypergraph release planner backed by `SQLite` closures and gate caches.

use crate::evidence::EvidenceLevel;
use crate::repo_index::{index_repo, run_quality_gates};
use crate::sqlite_store::SqliteHyperGraph;
use serde::Serialize;
use std::collections::BTreeSet;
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
    /// Content-addressed closure digest of the task's `sources:`.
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
    /// Typed 5-state evidence level for this release plan (`Proved`, `Tested`, or `Failed`).
    pub evidence: EvidenceLevel,
}

const RELEASE_GATES: &[&str] = &[
    "package",
    "gate-standards",
    "gate-security",
    "gate-formal",
    "gate-docs-site",
    "gate-wasm-browser",
    "gate-rust",
    "gate-runtime-c11",
    "gate-conformance-examples",
    "gate-embedded-gpu-cluster",
    "gate-coverage",
    "gate-mutations",
];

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

    let task_sources = parse_taskfile_sources(root);
    let mut gate_plans = Vec::new();
    let mut dirty_tasks = Vec::new();
    let mut cached_tasks = Vec::new();

    for &task in RELEASE_GATES {
        let sources = task_sources.get(task).cloned().unwrap_or_default();
        let digest = if sources.is_empty() {
            String::new()
        } else {
            SqliteHyperGraph::paths_closure_digest(root, &sources).unwrap_or_default()
        };
        let is_cached = !digest.is_empty()
            && store
                .check_gate_cached(task, &digest, compiler_digest)
                .ok()
                .flatten()
                .is_some();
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
    let evidence = if !gates.passed {
        EvidenceLevel::Failed
    } else if ready_to_release {
        EvidenceLevel::Proved
    } else {
        EvidenceLevel::Tested
    };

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
        evidence,
    })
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

fn parse_taskfile_sources(root: &Path) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut map = std::collections::BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(root.join("Taskfile.yml")) else {
        return map;
    };
    let mut current_task: Option<String> = None;
    let mut in_sources = false;
    for line in text.lines() {
        if line.starts_with("  ") && !line.starts_with("   ") && line.trim_end().ends_with(':') {
            let name = line.trim().trim_end_matches(':').to_string();
            current_task = Some(name);
            in_sources = false;
            continue;
        }
        if line.trim() == "sources:" {
            in_sources = true;
            continue;
        }
        if in_sources {
            if let Some(item) = line.strip_prefix("      - ") {
                if let Some(task) = &current_task {
                    map.entry(task.clone())
                        .or_insert_with(Vec::new)
                        .push(item.trim().to_string());
                }
            } else if !line.trim().is_empty() {
                in_sources = false;
            }
        }
    }
    map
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
    fn parse_taskfile_sources_extracts_gate_inputs() {
        let dir = std::env::temp_dir().join(format!("prpl_rp_{}", crate::uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Taskfile.yml"),
            "tasks:\n  package:\n    sources:\n      - VERSION\n      - Cargo.toml\n    cmds:\n      - echo ok\n",
        )
        .unwrap();
        let parsed = parse_taskfile_sources(&dir);
        assert_eq!(
            parsed.get("package").unwrap(),
            &vec!["VERSION".to_string(), "Cargo.toml".to_string()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn touches_prefix_matches_changed_and_affected() {
        assert!(touches_prefix(&["docs/a.md".into()], &[], &["docs/"]));
        assert!(touches_prefix(&[], &["web/index.html".into()], &["web/"]));
        assert!(!touches_prefix(&["README.md".into()], &[], &["crates/"]));
    }
}
