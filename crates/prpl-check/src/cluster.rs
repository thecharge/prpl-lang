//! `cluster.toml` parser and static validator (`E045`, `S-SET-1..8`).

use prpl_diag::Diagnostic;
use prpl_pkg::AppMemoryConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Parsed `cluster.toml` runtime and deployment settings (`S-SET-1..8`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterConfig {
    /// `[memory]` global backend, budget, spill mode, pointer width, and per-package overrides.
    #[serde(default)]
    pub memory: ClusterMemory,
    /// `[scheduler]` concurrency scheduler mode and worker core count.
    #[serde(default)]
    pub scheduler: ClusterScheduler,
    /// `[otel]` / `[telemetry]` OpenTelemetry mode and export target.
    #[serde(default, alias = "telemetry")]
    pub otel: ClusterOtel,
    /// `[stages]` distributed stage topology and transport settings.
    #[serde(default)]
    pub stages: BTreeMap<String, StageConfig>,
}

/// `[memory]` section of `cluster.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterMemory {
    /// Global memory backend (`"tree"`, `"slab"`, `"auto"`, `"fixed_slab"`).
    #[serde(default = "default_backend")]
    pub backend: String,
    /// Spill mode (`"disk"` or `"none"`).
    #[serde(default = "default_spill")]
    pub spill: String,
    /// Optional memory budget string (e.g. `"512MB"`, `"4GB"`).
    pub budget: Option<String>,
    /// Pointer slot width (`32` or `64`).
    #[serde(default = "default_pointer_bits")]
    pub pointer_bits: u8,
    /// Per-package memory backend overrides (`[memory.packages]`).
    #[serde(default)]
    pub packages: BTreeMap<String, String>,
}

impl Default for ClusterMemory {
    fn default() -> Self {
        Self {
            backend: default_backend(),
            spill: default_spill(),
            budget: None,
            pointer_bits: default_pointer_bits(),
            packages: BTreeMap::new(),
        }
    }
}

/// `[scheduler]` section of `cluster.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterScheduler {
    /// Scheduler policy: `"work_stealing"` or `"pinned"`.
    #[serde(default = "default_sched_mode")]
    pub mode: String,
    /// Optional explicit worker core count (`>= 1`).
    pub cores: Option<usize>,
}

impl Default for ClusterScheduler {
    fn default() -> Self {
        Self {
            mode: default_sched_mode(),
            cores: None,
        }
    }
}

/// `[otel]` section of `cluster.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterOtel {
    /// Telemetry mode: `"off"`, `"file"`, or `"stream"`.
    #[serde(default = "default_otel_mode")]
    pub mode: String,
    /// Optional endpoint or file path.
    pub endpoint: Option<String>,
    /// Optional local telemetry file (`mode = "file"`).
    #[serde(default)]
    pub file: Option<String>,
}

impl Default for ClusterOtel {
    fn default() -> Self {
        Self {
            mode: default_otel_mode(),
            endpoint: None,
            file: None,
        }
    }
}

/// One distributed `@stage` configuration entry in `cluster.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageConfig {
    /// Target host or node addresses.
    #[serde(default)]
    pub nodes: Vec<String>,
    /// Transport override (`"auto"`, `"shm"`, `"gpu"`, `"rdma"`, `"quic"`, `"tcp"`).
    #[serde(default = "default_transport")]
    pub transport: String,
}

fn default_backend() -> String {
    "auto".to_owned()
}
fn default_spill() -> String {
    "disk".to_owned()
}
const fn default_pointer_bits() -> u8 {
    32
}
fn default_sched_mode() -> String {
    "work_stealing".to_owned()
}
fn default_otel_mode() -> String {
    "off".to_owned()
}
fn default_transport() -> String {
    "auto".to_owned()
}

impl ClusterConfig {
    /// Convert memory settings into `prpl_pkg::AppMemoryConfig` for contract checks.
    pub fn to_app_memory_config(&self, mem_limit_wrapped: Vec<String>) -> AppMemoryConfig {
        AppMemoryConfig {
            backend: self.memory.backend.clone(),
            spill: self.memory.spill.clone(),
            pointer_bits: self.memory.pointer_bits,
            package_overrides: self.memory.packages.clone(),
            mem_limit_wrapped,
        }
    }
}

/// Parse `cluster.toml` text into [`ClusterConfig`] (`E045`).
pub fn parse_cluster_toml(src: &str, file: &str) -> Result<ClusterConfig, Box<Diagnostic>> {
    toml::from_str(src).map_err(|err| {
        Box::new(Diagnostic::error(
            "E045",
            file,
            1,
            "invalid cluster.toml syntax",
            format!("Could not parse cluster.toml: {err}."),
            "Fix the TOML syntax in cluster.toml.",
        ))
    })
}

/// Statically validate `cluster.toml` settings (`E045`, `S-SET-1..8`).
pub fn validate_cluster_config(cfg: &ClusterConfig, file: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let valid_backends = ["tree", "slab", "auto", "fixed_slab"];
    if !valid_backends.contains(&cfg.memory.backend.as_str()) {
        diags.push(e045(
            file,
            format!("unknown memory backend '{}'", cfg.memory.backend),
            "Valid memory backends are tree, slab, auto, and fixed_slab.",
            "Set memory.backend to tree, slab, auto, or fixed_slab.",
        ));
    }
    for (pkg, b) in &cfg.memory.packages {
        if !valid_backends.contains(&b.as_str()) {
            diags.push(e045(
                file,
                format!("unknown memory backend '{b}' for package '{pkg}'"),
                "Per-package overrides must use tree, slab, auto, or fixed_slab.",
                format!("Fix [memory.packages] {pkg} in cluster.toml."),
            ));
        }
    }
    if !matches!(cfg.memory.spill.as_str(), "disk" | "none") {
        diags.push(e045(
            file,
            format!("invalid spill mode '{}'", cfg.memory.spill),
            "Memory spill must be disk or none.",
            "Set memory.spill to \"disk\" or \"none\".",
        ));
    }
    if cfg.memory.spill == "none" && cfg.memory.budget.is_none() {
        diags.push(e045(
            file,
            "zero-storage mode requires a memory budget",
            "When spill is none, cluster.toml must declare memory.budget.",
            "Add budget = \"512MB\" under [memory] in cluster.toml.",
        ));
    }
    if let Some(budget) = &cfg.memory.budget
        && parse_budget_bytes(budget).is_none()
    {
        diags.push(e045(
            file,
            format!("invalid memory budget '{budget}'"),
            "Budget must be a positive number with B, KB, MB, or GB unit.",
            "Write a budget like \"512MB\" or \"4GB\".",
        ));
    }
    if !matches!(cfg.memory.pointer_bits, 32 | 64) {
        diags.push(e045(
            file,
            format!("invalid pointer_bits {}", cfg.memory.pointer_bits),
            "Pointer width must be 32 or 64.",
            "Set memory.pointer_bits to 32 or 64.",
        ));
    }
    if !matches!(cfg.scheduler.mode.as_str(), "work_stealing" | "pinned") {
        diags.push(e045(
            file,
            format!("invalid scheduler mode '{}'", cfg.scheduler.mode),
            "Scheduler mode must be work_stealing or pinned.",
            "Set scheduler.mode to work_stealing or pinned.",
        ));
    }
    if cfg.scheduler.cores == Some(0) {
        diags.push(e045(
            file,
            "scheduler.cores cannot be 0",
            "At least one worker core is required.",
            "Set scheduler.cores to 1 or greater.",
        ));
    }
    if !matches!(cfg.otel.mode.as_str(), "off" | "file" | "stream") {
        diags.push(e045(
            file,
            format!("invalid otel mode '{}'", cfg.otel.mode),
            "OpenTelemetry mode must be off, file, or stream.",
            "Set otel.mode to off, file, or stream.",
        ));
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
            diags.push(e045(
                file,
                format!("stage '{stage_name}' has no nodes"),
                "Every configured @stage requires at least one target node.",
                format!("Add nodes = [\"host:port\"] under [stages.{stage_name}]."),
            ));
        }
        if !matches!(
            stage.transport.as_str(),
            "auto" | "shm" | "gpu" | "rdma" | "quic" | "tcp"
        ) {
            diags.push(e045(
                file,
                format!(
                    "invalid transport '{}' for stage '{stage_name}'",
                    stage.transport
                ),
                "Valid transports are auto, shm, gpu, rdma, quic, and tcp.",
                "Set stage transport to auto or a supported protocol.",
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

fn e045(
    file: &str,
    msg: impl Into<String>,
    why: impl Into<String>,
    fix: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error("E045", file, 1, msg, why, fix)
}
