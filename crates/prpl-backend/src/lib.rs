//! Capability-advertising compiler backend facade (`Task 6.5`, `BACKLOG.md` §12.2).

use prpl_pir::PirModule;

pub mod fn_cache;
pub mod mobile_targets;
pub mod toolchain;

/// Individual capability flag for a backend adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TargetCap {
    /// Supports OS worker threads.
    Threads = 1 << 0,
    /// Supports dynamic region heap allocation.
    Heap = 1 << 1,
    /// Supports disk spill (`spill = "disk"`).
    Spill = 1 << 2,
    /// Supports `@gpu` kernel emission.
    Gpu = 1 << 3,
    /// Supports hardware SIMD vectorization.
    Simd = 1 << 4,
}

impl TargetCap {
    /// All capability flags in canonical order.
    pub const ALL: [Self; 5] = [
        Self::Threads,
        Self::Heap,
        Self::Spill,
        Self::Gpu,
        Self::Simd,
    ];

    /// Plain-English capability label used in diagnostics.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Threads => "threads",
            Self::Heap => "heap",
            Self::Spill => "disk spill",
            Self::Gpu => "@gpu kernels",
            Self::Simd => "hardware SIMD",
        }
    }
}

/// Capabilities declared by a concrete compiler backend adapter.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TargetCapabilities(u8);

impl TargetCapabilities {
    /// Create an empty capability set.
    #[must_use]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Return a new set with `cap` enabled.
    #[must_use]
    pub const fn with(self, cap: TargetCap) -> Self {
        Self(self.0 | (cap as u8))
    }

    /// Return whether `cap` is enabled.
    #[must_use]
    pub const fn has(self, cap: TargetCap) -> bool {
        (self.0 & (cap as u8)) != 0
    }

    /// Return all missing capabilities required by `needed` that `self` lacks.
    pub fn missing_for(self, needed: Self) -> Vec<TargetCap> {
        TargetCap::ALL
            .into_iter()
            .filter(|&c| needed.has(c) && !self.has(c))
            .collect()
    }
}

/// Backend selection precedence: `--backend` CLI flag > per-stage `cluster.toml`
/// > `[build] backend` > default `"c11"`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackendSelection {
    /// Explicit CLI `--backend <name>` override.
    pub cli_backend: Option<String>,
    /// Per-stage override from `cluster.toml` (`[stages.<name>] backend = ...`).
    pub stage_backend: Option<String>,
    /// Package manifest `[build] backend = ...`.
    pub build_backend: Option<String>,
}

impl BackendSelection {
    /// Resolve the winning backend identifier deterministically.
    pub fn resolve(&self) -> &str {
        self.cli_backend
            .as_deref()
            .or(self.stage_backend.as_deref())
            .or(self.build_backend.as_deref())
            .unwrap_or("c11")
    }
}

/// Validate that `adapter` supports every capability in `required`.
pub fn validate_adapter_capabilities(
    adapter: &dyn BackendAdapter,
    required: TargetCapabilities,
) -> Result<(), String> {
    let missing = adapter.capabilities().missing_for(required);
    if missing.is_empty() {
        return Ok(());
    }
    let names: Vec<&str> = missing.into_iter().map(TargetCap::label).collect();
    Err(format!(
        prpl_diag::error_text!(capability_mismatch),
        adapter.name(),
        names.join(", ")
    ))
}

/// Pluggable compiler backend adapter consuming verified PIR.
pub trait BackendAdapter {
    /// Short identifier (e.g. `"c11"`, `"llvm"`, `"cranelift"`, `"wasm-lite"`).
    fn name(&self) -> &'static str;

    /// Declare supported capabilities for static target validation.
    fn capabilities(&self) -> TargetCapabilities;

    /// Emit backend source text from a verified `PirModule`.
    fn emit(&self, module: &PirModule) -> Result<String, String>;
}
