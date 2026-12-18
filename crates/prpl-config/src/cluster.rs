//! Cluster settings shared by package resolution and runtime validation.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Validate telemetry modes before the compiler starts a program.
pub fn valid_otel_mode(mode: &str) -> bool {
    matches!(mode, "off" | "file" | "stream")
}

/// Application-wide memory settings derived from `cluster.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMemoryConfig {
    /// Global memory backend (`"tree"`, `"slab"`, `"auto"`, `"fixed_slab"`).
    pub backend: String,
    /// Spill mode (`"disk"` or `"none"`).
    pub spill: String,
    /// Target pointer width (`32` or `64`).
    pub pointer_bits: u8,
    /// Per-package backend overrides from `[memory.packages]`.
    pub package_overrides: BTreeMap<String, String>,
    /// Packages whose calls are explicitly enclosed in `mem.limit` by the app.
    pub mem_limit_wrapped: Vec<String>,
}

impl Default for AppMemoryConfig {
    fn default() -> Self {
        ClusterConfig::default().to_app_memory_config(Vec::new())
    }
}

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
    /// Convert memory settings into [`AppMemoryConfig`] for contract checks.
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
