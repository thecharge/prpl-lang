//! Multi-backend semantic parity matrix indexer and Gate #4 (`gate_backend_parity_matrix`).
//!
//! Indexes `tooling/standards/parity_matrix.toml` and `crates/prpl-stdlib-meta/src/catalog.rs`
//! into `idx:feature` edges, records `run:parity` (`output_sha`) edges across all 8 canonical
//! backends (`vm-tree`, `vm-slab`, `c11-o0`, `c11-o3`, `llvm`, `cranelift`, `wasm`,
//! `embedded-rv32`), and fails closed on `COUNT(DISTINCT output_sha) > 1` or missing coverage.

use super::{GateViolation, err_io};
use crate::graph::HyperGraph;
use crate::sqlite_store::{QueryFactory, SqliteHyperGraph};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

pub use prpl_constants::graph::{EDGE_IDX_FEATURE, EDGE_RUN_PARITY, PARITY_MATRIX_TOML_REL};

/// Canonical 8 PRPL execution backends checked by Gate #4.
pub const CANONICAL_BACKENDS: &[&str] = &[
    "vm-tree",
    "vm-slab",
    "c11-o0",
    "c11-o3",
    "llvm",
    "cranelift",
    "wasm",
    "embedded-rv32",
];

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ParityMatrixFile {
    parity: ParitySettings,
    features: Vec<FeatureSpec>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct ParitySettings {
    required_backends: Vec<String>,
    require_recorded_runs: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct FeatureSpec {
    id: String,
    #[serde(default)]
    backends: Vec<String>,
}

impl Default for ParitySettings {
    fn default() -> Self {
        Self {
            required_backends: CANONICAL_BACKENDS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            require_recorded_runs: true,
        }
    }
}

fn load_matrix(root: &Path) -> ParityMatrixFile {
    let Ok(raw) = std::fs::read_to_string(root.join(PARITY_MATRIX_TOML_REL)) else {
        return ParityMatrixFile {
            parity: ParitySettings {
                require_recorded_runs: false,
                ..ParitySettings::default()
            },
            features: Vec::new(),
        };
    };
    toml::from_str::<ParityMatrixFile>(&raw).unwrap_or_default()
}

/// Index `tooling/standards/parity_matrix.toml` and stdlib catalog modules into `idx:feature`.
pub(super) fn index_parity_matrix(
    store: &mut SqliteHyperGraph,
    root: &Path,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    store
        .delete_edges_by_kind(EDGE_IDX_FEATURE)
        .map_err(err_io)?;
    let cfg = load_matrix(root);
    let file_node = format!("file:{PARITY_MATRIX_TOML_REL}");
    let mut seen_features = BTreeSet::new();

    for feat in &cfg.features {
        seen_features.insert(feat.id.clone());
        let backends = if feat.backends.is_empty() {
            &cfg.parity.required_backends
        } else {
            &feat.backends
        };
        for backend in backends {
            batch.add_edge(
                &[
                    EDGE_IDX_FEATURE,
                    &file_node,
                    &format!("feature:{}", feat.id),
                    &format!("backend:{backend}"),
                ],
                1,
                0,
            );
        }
    }

    index_stdlib_catalog_features(root, &cfg.parity.required_backends, &seen_features, batch);
    Ok(())
}

fn index_stdlib_catalog_features(
    root: &Path,
    default_backends: &[String],
    seen: &BTreeSet<String>,
    batch: &mut HyperGraph,
) {
    let rel = "crates/prpl-stdlib-meta/src/catalog.rs";
    if !root.join(rel).is_file() {
        return;
    }
    let file_node = format!("file:{rel}");
    for module in prpl_stdlib_meta::STD_MODULES {
        let short = module.path.strip_prefix("std/").unwrap_or(module.path);
        let fid = format!("std.{short}");
        if seen.contains(&fid) || short == "gpu" {
            continue;
        }
        for backend in default_backends {
            let applicable = match backend.as_str() {
                "vm-tree" | "vm-slab" | "c11-o0" | "c11-o3" | "llvm" => module.targets.native,
                "wasm" => module.targets.wasm,
                "embedded-rv32" => module.targets.embedded,
                "cranelift" => matches!(short, "bits" | "text" | "math"),
                _ => false,
            };
            if applicable {
                batch.add_edge(
                    &[
                        EDGE_IDX_FEATURE,
                        &file_node,
                        &format!("feature:{fid}"),
                        &format!("backend:{backend}"),
                    ],
                    1,
                    0,
                );
            }
        }
    }
}

/// Record a backend parity execution observation (`run:parity`) into `store`.
pub fn record_parity_run(
    store: &SqliteHyperGraph,
    feature: &str,
    backend: &str,
    output_sha: &str,
    elapsed_ns: u64,
) -> io::Result<String> {
    store
        .record_edge(
            &[
                EDGE_RUN_PARITY,
                &format!("feature:{feature}"),
                &format!("backend:{backend}"),
                &format!("output_sha:{output_sha}"),
            ],
            1,
            elapsed_ns,
        )
        .map_err(err_io)
}

/// Gate #4: fail closed on divergent `output_sha` across backends or missing backend coverage.
pub fn gate_backend_parity_matrix(
    store: &SqliteHyperGraph,
    root: &Path,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let cfg = load_matrix(root);
    let required = load_required_feature_backends(store)?;
    let runs = load_parity_runs(store)?;

    if cfg.parity.require_recorded_runs && required.is_empty() && runs.is_empty() {
        violations.push(GateViolation {
            rule: "backend_parity_missing_coverage".to_string(),
            subject: "parity_matrix".to_string(),
            detail: "no idx:feature or run:parity observations recorded".to_string(),
        });
    }

    for (feature, expected_backends) in &required {
        match runs.get(feature) {
            Some(backend_shas) => {
                check_feature_parity(feature, expected_backends, backend_shas, violations);
            }
            None if cfg.parity.require_recorded_runs => {
                violations.push(GateViolation {
                    rule: "backend_parity_missing_coverage".to_string(),
                    subject: feature.clone(),
                    detail: "no run:parity observations recorded".to_string(),
                });
            }
            None => {}
        }
    }

    let default_req: BTreeSet<String> = cfg.parity.required_backends.into_iter().collect();
    for (feature, backend_shas) in &runs {
        if !required.contains_key(feature) {
            check_feature_parity(feature, &default_req, backend_shas, violations);
        }
    }
    Ok(())
}

fn check_feature_parity(
    feature: &str,
    expected_backends: &BTreeSet<String>,
    backend_shas: &BTreeMap<String, BTreeSet<String>>,
    violations: &mut Vec<GateViolation>,
) {
    let distinct_shas: BTreeSet<&str> = backend_shas
        .values()
        .flat_map(|s| s.iter().map(String::as_str))
        .collect();
    if distinct_shas.len() > 1 {
        violations.push(GateViolation {
            rule: "backend_parity_divergence".to_string(),
            subject: feature.to_string(),
            detail: format!(
                "COUNT(DISTINCT output_sha)={} > 1 across backends ({:?})",
                distinct_shas.len(),
                distinct_shas
            ),
        });
    }
    for req_backend in expected_backends {
        if !backend_shas.contains_key(req_backend) {
            violations.push(GateViolation {
                rule: "backend_parity_missing_coverage".to_string(),
                subject: format!("{feature}::{req_backend}"),
                detail: format!("missing run:parity coverage for backend `{req_backend}`"),
            });
        }
    }
}

fn load_required_feature_backends(
    store: &SqliteHyperGraph,
) -> io::Result<BTreeMap<String, BTreeSet<String>>> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_THREE_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_IDX_FEATURE.as_bytes()], |r| {
            Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })
        .map_err(err_io)?;
    let mut out = BTreeMap::<String, BTreeSet<String>>::new();
    for row in rows {
        let (feat_node, backend_node) = row.map_err(err_io)?;
        let feat = feat_node
            .strip_prefix("feature:")
            .unwrap_or(&feat_node)
            .to_string();
        let backend = backend_node
            .strip_prefix("backend:")
            .unwrap_or(&backend_node)
            .to_string();
        out.entry(feat).or_default().insert(backend);
    }
    Ok(out)
}

type ParityRunMap = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;

fn load_parity_runs(store: &SqliteHyperGraph) -> io::Result<ParityRunMap> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_THREE_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_RUN_PARITY.as_bytes()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(err_io)?;
    let mut out: ParityRunMap = BTreeMap::new();
    for row in rows {
        let (feat_node, backend_node, sha_node) = row.map_err(err_io)?;
        let feat = feat_node
            .strip_prefix("feature:")
            .unwrap_or(&feat_node)
            .to_string();
        let backend = backend_node
            .strip_prefix("backend:")
            .unwrap_or(&backend_node)
            .to_string();
        let sha = sha_node
            .strip_prefix("output_sha:")
            .unwrap_or(&sha_node)
            .to_string();
        out.entry(feat)
            .or_default()
            .entry(backend)
            .or_default()
            .insert(sha);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "parity_matrix_tests.rs"]
mod tests;
