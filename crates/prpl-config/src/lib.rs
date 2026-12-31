//! Central authoritative configuration and manifest crate for PRPL.
//!
//! Every compiler, checker, decorator evaluator, formatter, spell-checker,
//! structured logger, memory runtime, and build pipeline reads its defaults
//! from this crate. Running `prpl config --json` or `prpl config --markdown`
//! prints the live manifest directly from these structs so docs never drift.

pub mod board;
pub mod cli;
pub mod cluster;
pub mod compliance;
pub mod graph_advisory;
pub mod lessons;
pub mod manifest;
pub mod ntp;
pub mod quality;
pub mod readme;
pub mod release;
pub mod spell;
pub mod starter;
pub mod svd;

use prpl_constants::{
    DEFAULT_SKIP_DIRS, PRPL_AUTHOR, PRPL_LICENSE, PRPL_WEBSITE, SECRET_REDACT_KEYS,
};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// Default compile-time `@decorator` expansion budget (`S-DEC-5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecoratorBudgetConfig {
    /// Maximum AST evaluation steps allowed per decorator expansion.
    pub max_steps: usize,
    /// Maximum AST nodes synthesized per decorator expansion.
    pub max_nodes: usize,
}

impl Default for DecoratorBudgetConfig {
    fn default() -> Self {
        Self {
            max_steps: 10_000,
            max_nodes: 4_096,
        }
    }
}

/// Default static code-quality and security compliance thresholds (`S-CMP-1..6`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceDefaultsConfig {
    /// Maximum physical lines per source file.
    #[serde(default = "compliance::default_max_file_lines")]
    pub max_file_lines: usize,
    /// Maximum parameters per function.
    #[serde(default = "compliance::default_max_params")]
    pub max_params: usize,
    /// Maximum source lines per function before emitting `E017`.
    pub max_fn_lines: usize,
    /// Maximum cyclomatic/branching complexity per function before emitting `E017`.
    pub max_complexity: usize,
    /// Maximum block nesting depth per function before emitting `E017`.
    pub max_nesting: usize,
    /// Maximum `@allow_mutation` / `@allow_unsafe` / `@ignore_metric` escape hatches per package (`E019`).
    pub max_escape_hatches: usize,
    /// Default level when no `pkg.toml` is present.
    pub default_level: u8,
}

impl Default for ComplianceDefaultsConfig {
    fn default() -> Self {
        let package = manifest::ComplianceConfig::default();
        Self {
            max_file_lines: package.max_file_lines,
            max_params: package.max_params,
            max_fn_lines: package.max_fn_lines,
            max_complexity: package.max_complexity,
            max_nesting: package.max_nesting,
            max_escape_hatches: package.max_escape_hatches,
            default_level: manifest::default_level(),
        }
    }
}

/// Canonical formatter configuration (`prpl fmt`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FmtConfig {
    /// Spaces per indentation level.
    pub indent_spaces: usize,
    /// Target maximum line width.
    pub max_line_width: usize,
    /// Maximum directory recursion depth (0 = unlimited).
    pub max_depth: usize,
    /// Directories skipped automatically during recursive traversal.
    pub skip_dirs: Vec<String>,
}

impl Default for FmtConfig {
    fn default() -> Self {
        Self {
            indent_spaces: 4,
            max_line_width: 100,
            max_depth: 32,
            skip_dirs: DEFAULT_SKIP_DIRS.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

/// Default syntax regions inspected by the offline spell checker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellScopeDefaults {
    /// Check `///` doc comments and `//` line comments.
    pub comments: bool,
    /// Check `camelCase` / `snake_case` identifiers.
    pub identifiers: bool,
    /// Check string literals.
    pub strings: bool,
}

impl Default for SpellScopeDefaults {
    fn default() -> Self {
        Self {
            comments: true,
            identifiers: true,
            strings: false,
        }
    }
}

/// Default spell-checker configuration (`prpl spell` / `[spell]` in `pkg.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpellDefaultsConfig {
    /// Enable offline spell checking by default.
    pub enabled: bool,
    /// Syntax regions inspected by the spell checker.
    pub scope: SpellScopeDefaults,
    /// Maximum directory recursion depth during `prpl spell`.
    pub max_depth: usize,
    /// Default allowed domain terms (`extra_words` allow-list).
    pub extra_words: Vec<String>,
    /// Default forbidden terms (`forbidden_words` deny-list, always flagged).
    pub forbidden_words: Vec<String>,
    /// Directories skipped automatically during recursive traversal.
    pub skip_dirs: Vec<String>,
}

impl Default for SpellDefaultsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            scope: SpellScopeDefaults::default(),
            max_depth: 32,
            extra_words: Vec::new(),
            forbidden_words: Vec::new(),
            skip_dirs: DEFAULT_SKIP_DIRS.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

/// Pino-style structured JSON logger defaults (`std/log`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogConfig {
    /// Minimum active log level (`debug`, `info`, `warn`, `error`, `silent`).
    pub default_level: String,
    /// Environment variable controlling runtime log level override.
    pub level_env: String,
    /// Emit Pino-compatible numeric level codes (20=debug, 30=info, 40=warn, 50=error).
    pub pino_numeric_levels: bool,
    /// Automatically attach active `@span` `trace_id` and `span_id`.
    pub inject_otel_context: bool,
    /// Field names automatically replaced with `"[REDACTED]"`.
    pub redact_keys: Vec<String>,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            default_level: "info".to_owned(),
            level_env: prpl_constants::env::LOG_LEVEL.to_owned(),
            pino_numeric_levels: true,
            inject_otel_context: true,
            redact_keys: SECRET_REDACT_KEYS.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

/// Memory runtime and streaming buffer defaults (`std/mem`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryDefaultsConfig {
    /// Default memory cap in MiB when `mem.limit` is configured for bounded tasks.
    pub default_limit_mb: usize,
    /// Maximum HTTP body before a server supplies its own bound.
    #[serde(default = "default_body_bytes")]
    pub max_body_bytes: usize,
    /// Default streaming chunk size in bytes (`read_chunks`).
    pub stream_chunk_bytes: usize,
    /// Default spill policy in zero-storage packages.
    pub zero_storage_spill: String,
    /// Preferred arena backend (`tree` or `slab`).
    pub preferred_backend: String,
}

const fn default_body_bytes() -> usize {
    prpl_constants::memory::MAX_BODY_BYTES
}

impl Default for MemoryDefaultsConfig {
    fn default() -> Self {
        Self {
            default_limit_mb: 64,
            max_body_bytes: default_body_bytes(),
            stream_chunk_bytes: prpl_constants::memory::STREAM_CHUNK_BYTES,
            zero_storage_spill: "forbid".to_owned(),
            preferred_backend: "tree".to_owned(),
        }
    }
}

/// Compiler build, Unison CAS cache, and execution defaults (`prpl build` / `prpl run`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildDefaultsConfig {
    /// Default native backend (`c11`, `cranelift`, `llvm`, `gpu`, `wasm-lite`).
    pub default_backend: String,
    /// Enable Unison content-addressed caching for `prpl build` and `prpl run`.
    pub cas_enabled: bool,
    /// Environment variable overriding the CAS cache directory.
    pub cache_dir_env: String,
    /// Enforce deterministic reproducible sorting and flags.
    pub reproducible: bool,
    /// Maximum generic monomorphization recursion depth.
    pub max_mono_depth: usize,
}

impl Default for BuildDefaultsConfig {
    fn default() -> Self {
        Self {
            default_backend: "c11".to_owned(),
            cas_enabled: true,
            cache_dir_env: prpl_constants::CACHE_DIR_ENV.to_owned(),
            reproducible: true,
            max_mono_depth: 32,
        }
    }
}

/// Complete, serializable compiler and runtime configuration manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompilerConfigManifest {
    /// Toolchain version string.
    pub version: String,
    /// Language author attribution.
    pub author: String,
    /// Official project website.
    pub website: String,
    /// License identifier.
    pub license: String,
    /// Compile-time decorator expansion budget.
    pub decorator_budget: DecoratorBudgetConfig,
    /// Static compliance gate thresholds.
    pub compliance: ComplianceDefaultsConfig,
    /// Formatter settings.
    pub fmt: FmtConfig,
    /// Offline spell-checker settings.
    pub spell: SpellDefaultsConfig,
    /// Pino-style structured logging settings.
    pub log: LogConfig,
    /// Memory runtime and streaming buffer settings.
    pub memory: MemoryDefaultsConfig,
    /// Build, backend, and CAS settings.
    pub build: BuildDefaultsConfig,
}

impl Default for CompilerConfigManifest {
    fn default() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            author: PRPL_AUTHOR.to_owned(),
            website: PRPL_WEBSITE.to_owned(),
            license: PRPL_LICENSE.to_owned(),
            decorator_budget: DecoratorBudgetConfig::default(),
            compliance: ComplianceDefaultsConfig::default(),
            fmt: FmtConfig::default(),
            spell: SpellDefaultsConfig::default(),
            log: LogConfig::default(),
            memory: MemoryDefaultsConfig::default(),
            build: BuildDefaultsConfig::default(),
        }
    }
}

impl CompilerConfigManifest {
    /// Serialize the full configuration manifest as pretty JSON.
    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Render the full configuration manifest as plain-English Markdown tables.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# PRPL Compiler and Runtime Configuration Manifest\n");
        let _ = writeln!(
            out,
            "Every compiler and runtime default comes from the central `prpl-config` crate."
        );
        let _ = writeln!(
            out,
            "Run `prpl config --json` or `prpl config --markdown` to print this manifest live.\n"
        );
        self.write_identity_and_compliance_md(&mut out);
        self.write_tooling_md(&mut out);
        self.write_runtime_md(&mut out);
        out
    }

    fn write_identity_and_compliance_md(&self, out: &mut String) {
        let _ = writeln!(out, "## Toolchain Identity\n");
        let _ = writeln!(out, "| Setting | Value |");
        let _ = writeln!(out, "| :--- | :--- |");
        let _ = writeln!(out, "| `version` | `{}` |", self.version);
        let _ = writeln!(out, "| `author` | `{}` |", self.author);
        let _ = writeln!(out, "| `website` | `{}` |", self.website);
        let _ = writeln!(out, "| `license` | `{}` |\n", self.license);

        let _ = writeln!(out, "## Decorator Budget (`DecoratorBudgetConfig`)\n");
        let _ = writeln!(out, "| Setting | Default | Meaning |");
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        let _ = writeln!(
            out,
            "| `max_steps` | `{}` | Maximum compile-time evaluation steps per decorator |",
            self.decorator_budget.max_steps
        );
        let _ = writeln!(
            out,
            "| `max_nodes` | `{}` | Maximum AST nodes created per decorator |\n",
            self.decorator_budget.max_nodes
        );

        let _ = writeln!(out, "## Static Compliance (`[compliance]` in `pkg.toml`)\n");
        let _ = writeln!(
            out,
            "These limits apply at Level 2. Each package setting overrides the default for its selected level.\n"
        );
        let _ = writeln!(out, "| Setting | Default | Meaning |");
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        let _ = writeln!(
            out,
            "| `max_fn_lines` | `{}` | Maximum lines per function (`E017`) |",
            self.compliance.max_fn_lines
        );
        let _ = writeln!(
            out,
            "| `max_complexity` | `{}` | Maximum branching complexity per function (`E017`) |",
            self.compliance.max_complexity
        );
        let _ = writeln!(
            out,
            "| `max_nesting` | `{}` | Maximum block nesting depth (`E017`) |",
            self.compliance.max_nesting
        );
        let _ = writeln!(
            out,
            "| `max_escape_hatches` | `{}` | Maximum escape hatches per package (`E019`) |",
            self.compliance.max_escape_hatches
        );
        let _ = writeln!(
            out,
            "| `max_file_lines` | `{}` | Maximum lines per source file (`E017`) |",
            self.compliance.max_file_lines
        );
        let _ = writeln!(
            out,
            "| `max_params` | `{}` | Maximum parameters per function (`E017`) |",
            self.compliance.max_params
        );
        let _ = writeln!(
            out,
            "| `default_level` | `{}` | Default level for scripts without `pkg.toml` |\n",
            self.compliance.default_level
        );
    }

    fn write_tooling_md(&self, out: &mut String) {
        let _ = writeln!(
            out,
            "## Formatter and Spell Checker (`prpl fmt`, `prpl spell`)\n"
        );
        let _ = writeln!(out, "| Setting | Default | Meaning |");
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        let _ = writeln!(
            out,
            "| `fmt.indent_spaces` | `{}` | Canonical spaces per indent level |",
            self.fmt.indent_spaces
        );
        let _ = writeln!(
            out,
            "| `fmt.max_depth` | `{}` | Maximum recursive directory depth |",
            self.fmt.max_depth
        );
        let _ = writeln!(
            out,
            "| `spell.enabled` | `{}` | Enable offline spell checking (`W010`) |",
            self.spell.enabled
        );
        let _ = writeln!(
            out,
            "| `spell.max_depth` | `{}` | Maximum recursive directory depth |",
            self.spell.max_depth
        );
        let _ = writeln!(
            out,
            "| `skip_dirs` | `{}` | Directories skipped during recursive walks |\n",
            self.fmt.skip_dirs.join(", ")
        );

        let _ = writeln!(out, "## Structured Logger (`std/log`, Pino-Compatible)\n");
        let _ = writeln!(out, "| Setting | Default | Meaning |");
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        let _ = writeln!(
            out,
            "| `default_level` | `{}` | Minimum active log level |",
            self.log.default_level
        );
        let _ = writeln!(
            out,
            "| `level_env` | `{}` | Environment variable overriding log level |",
            self.log.level_env
        );
        let _ = writeln!(
            out,
            "| `pino_numeric_levels` | `{}` | Emit Pino numeric codes (20/30/40/50) |",
            self.log.pino_numeric_levels
        );
        let _ = writeln!(
            out,
            "| `inject_otel_context` | `{}` | Attach active `@span` trace and span IDs |",
            self.log.inject_otel_context
        );
        let _ = writeln!(
            out,
            "| `redact_keys` | `{}` | Secret fields masked as `[REDACTED]` |\n",
            self.log.redact_keys.join(", ")
        );
    }

    fn write_runtime_md(&self, out: &mut String) {
        let _ = writeln!(out, "## Memory and Build Defaults\n");
        let _ = writeln!(out, "| Setting | Default | Meaning |");
        let _ = writeln!(out, "| :--- | :--- | :--- |");
        let _ = writeln!(
            out,
            "| `memory.default_limit_mb` | `{}` | Default bounded memory cap in MiB |",
            self.memory.default_limit_mb
        );
        let _ = writeln!(
            out,
            "| `memory.max_body_bytes` | `{}` | Default HTTP body limit before applying memory budgets |",
            self.memory.max_body_bytes
        );
        let _ = writeln!(
            out,
            "| `memory.stream_chunk_bytes` | `{}` | Read window for files and streamed HTTP JSON |",
            self.memory.stream_chunk_bytes
        );
        let _ = writeln!(
            out,
            "| `build.default_backend` | `{}` | Default native codegen backend |",
            self.build.default_backend
        );
        let _ = writeln!(
            out,
            "| `build.cas_enabled` | `{}` | Enable Unison content-addressed build and run cache |",
            self.build.cas_enabled
        );
        let _ = writeln!(
            out,
            "| `build.cache_dir_env` | `{}` | Environment variable overriding CAS path |",
            self.build.cache_dir_env
        );
        let _ = writeln!(
            out,
            "| `build.max_mono_depth` | `{}` | Maximum generic specialization recursion depth |",
            self.build.max_mono_depth
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_limits_support_legacy_and_explicit_configuration() {
        let defaults = MemoryDefaultsConfig::default();
        let mut old = serde_json::to_value(&defaults).unwrap();
        old.as_object_mut().unwrap().remove("max_body_bytes");
        assert_eq!(
            serde_json::from_value::<MemoryDefaultsConfig>(old.clone()).unwrap(),
            defaults
        );
        old["max_body_bytes"] = serde_json::json!(33_554_432);
        let configured: MemoryDefaultsConfig = serde_json::from_value(old).unwrap();
        assert_eq!(configured.max_body_bytes, 32 << 20);
        assert_eq!(configured.stream_chunk_bytes, 256 << 10);
    }

    #[test]
    fn manifest_roundtrips_json_and_renders_markdown() {
        let manifest = CompilerConfigManifest::default();
        let json = manifest.to_json_pretty();
        let decoded: CompilerConfigManifest = serde_json::from_str(&json).expect("valid json");
        assert_eq!(decoded, manifest);
        let md = manifest.to_markdown();
        assert!(md.contains("max_steps"));
        assert!(md.contains("PRPL_LOG_LEVEL"));
        assert!(md.contains("https://sndv.xyz"));
    }
}
