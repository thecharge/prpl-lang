//! `cluster.toml` parser and static validator (`E045`, `S-SET-1..8`).

pub use prpl_config::cluster::{
    ClusterConfig, ClusterMemory, ClusterOtel, ClusterScheduler, StageConfig,
};
use prpl_diag::Diagnostic;
use std::collections::BTreeMap;

/// Parse `cluster.toml` text into [`ClusterConfig`] (`E045`).
pub fn parse_cluster_toml(src: &str, file: &str) -> Result<ClusterConfig, Box<Diagnostic>> {
    toml::from_str(src)
        .map_err(|err| Box::new(prpl_diag::compliance::invalid_cluster_config(file, 1, &err)))
}

/// Statically validate `cluster.toml` settings (`E045`, `S-SET-1..8`).
pub fn validate_cluster_config(cfg: &ClusterConfig, file: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let valid_backends = prpl_constants::VALID_BACKENDS;
    if !valid_backends.contains(&cfg.memory.backend.as_str()) {
        diags.push(prpl_diag::cluster::unknown_backend(
            file,
            &cfg.memory.backend,
        ));
    }
    for (pkg, b) in &cfg.memory.packages {
        if !valid_backends.contains(&b.as_str()) {
            diags.push(prpl_diag::cluster::package_backend(file, b, pkg));
        }
    }
    if !matches!(cfg.memory.spill.as_str(), "disk" | "none") {
        diags.push(prpl_diag::cluster::spill_mode(file, &cfg.memory.spill));
    }
    if cfg.memory.spill == "none" && cfg.memory.budget.is_none() {
        diags.push(prpl_diag::cluster::zero_storage_budget(file));
    }
    if let Some(budget) = &cfg.memory.budget
        && parse_budget_bytes(budget).is_none()
    {
        diags.push(prpl_diag::cluster::invalid_budget(file, budget));
    }
    if !matches!(cfg.memory.pointer_bits, 32 | 64) {
        diags.push(prpl_diag::cluster::pointer_width(
            file,
            cfg.memory.pointer_bits,
        ));
    }
    if !matches!(cfg.scheduler.mode.as_str(), "work_stealing" | "pinned") {
        diags.push(prpl_diag::cluster::scheduler_mode(
            file,
            &cfg.scheduler.mode,
        ));
    }
    if cfg.scheduler.cores == Some(0) {
        diags.push(prpl_diag::cluster::scheduler_cores(file));
    }
    if !prpl_config::cluster::valid_otel_mode(&cfg.otel.mode) {
        diags.push(prpl_diag::cluster::otel_mode(file, &cfg.otel.mode));
    }
    validate_stages(&cfg.stages, file, &mut diags);
    diags
}

fn validate_stages(
    stages: &BTreeMap<String, StageConfig>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    for (stage_name, stage) in stages {
        if stage.nodes.is_empty() {
            diags.push(prpl_diag::cluster::missing_stage_nodes(file, stage_name));
        }
        if !matches!(
            stage.transport.as_str(),
            "auto" | "shm" | "gpu" | "rdma" | "quic" | "tcp"
        ) {
            diags.push(prpl_diag::cluster::stage_transport(
                file,
                &stage.transport,
                stage_name,
            ));
        }
    }
}

/// Parse human-readable memory budget string (`"64KB"`, `"512MB"`, `"4GB"`) into bytes.
pub fn parse_budget_bytes(raw: &str) -> Option<u64> {
    let s = raw.trim();
    let (num_str, mult) = if let Some(n) = s.strip_suffix("GB") {
        (n, 1024u64 * 1024 * 1024)
    } else if let Some(n) = s.strip_suffix("MB") {
        (n, 1024u64 * 1024)
    } else if let Some(n) = s.strip_suffix("KB") {
        (n, 1024u64)
    } else if let Some(n) = s.strip_suffix('B') {
        (n, 1u64)
    } else {
        return None;
    };
    let n = num_str.trim().parse::<u64>().ok()?;
    if n == 0 {
        return None;
    }
    n.checked_mul(mult)
}
