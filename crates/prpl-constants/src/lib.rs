//! Central normative constants for the PRPL toolchain (`S-LEX-3`, `S-TOOL-1`).
//!
//! All compiler, LSP, formatter, spell-checker, package, and CLI crates import
//! shared keywords, file names, skip directories, exit codes, and metadata here
//! instead of repeating hardcoded string literals.

pub mod embedded;
pub mod env;
pub mod graph;
pub mod http;
/// State budget for a compiled regular expression with repetition.
pub const REGEX_STATES: usize = 2048;
/// Maximum nesting of regex groups.
pub const REGEX_DEPTH: usize = 64;
/// Maximum alternatives supplied as separate file-search patterns.
pub const REGEX_PATTERNS: usize = 32;
/// Bound the independent runs in one fixed-point aggregation.
pub const FRAME_GROUP_LANES: usize = 16;

/// Emit the same limits for the hosted and embedded C engines.
#[must_use]
pub fn regex_limits() -> String {
    format!(
        "#define PRPL_RX_MAX_STATES {REGEX_STATES}u\n#define PRPL_RX_MAX_DEPTH {REGEX_DEPTH}\n#define PRPL_RX_MAX_PATTERNS {REGEX_PATTERNS}\n"
    )
}

pub mod integer;
pub mod memory;
pub mod regex;
pub mod security;
pub mod types;

/// Hosted file mode that requires durable atomic replacement.
pub const ATOMIC_WRITE: &str = "atomic";
/// Copy regular files in order, appending one newline per source before atomic publication.
pub const ATOMIC_LINES: &str = "atomic_lines";
/// Remove a file and sync its parent. Requires an empty text content argument.
pub const REMOVE_WRITE: &str = "remove";

/// Official PRPL language author attribution.
pub const PRPL_AUTHOR: &str = "Radoslav Sandov";

/// Official PRPL project website.
pub const PRPL_WEBSITE: &str = "https://sndv.xyz";

/// Official PRPL source repository URL.
pub const PRPL_REPOSITORY: &str = "https://github.com/thecharge/prpl-lang";

/// Official PRPL software license identifier.
pub const PRPL_LICENSE: &str = "MIT";

/// Source file extension for PRPL modules.
pub const PRPL_FILE_EXT: &str = "prpl";

/// Markdown documentation file extension.
pub const MARKDOWN_FILE_EXT: &str = "md";

/// Package manifest filename.
pub const MANIFEST_FILE: &str = "pkg.toml";

/// Deterministic lockfile filename.
pub const LOCK_FILE: &str = "prpl.lock";

/// Cluster and memory contract filename.
pub const CLUSTER_FILE: &str = "cluster.toml";

/// Environment key that overrides the project cache directory.
pub const CACHE_DIR_ENV: &str = "PRPL_CACHE_DIR";

/// Default project cache directory name.
pub const CACHE_DIR_NAME: &str = ".prpl-cache";

/// Subdirectory containing fetched dependencies for lockfile verification.
pub const DEPENDENCY_CACHE_NAME: &str = "deps";

/// Decorators that record an exception in compliance and security reports.
pub const ESCAPE_HATCH_DECORATORS: &[&str] = &["allow_mutation", "allow_unsafe", "ignore_metric"];

/// All 27 reserved PRPL keywords (`S-LEX-3`).
pub const PRPL_KEYWORDS: &[&str] = &[
    "use", "export", "type", "enum", "fn", "extern", "let", "mut", "if", "else", "is", "for", "in",
    "cap", "return", "yield", "defer", "skip", "stop", "exit", "or", "as", "test", "prove", "true",
    "false", "null",
];

/// Primary statement and declaration keywords suggested by LSP completion.
pub const LSP_COMPLETION_KEYWORDS: &[&str] = &[
    "use", "export", "type", "enum", "fn", "let", "mut", "if", "else", "is", "for", "in", "cap",
    "return", "yield", "defer", "skip", "stop", "exit", "or", "as", "test", "prove",
];

/// Directories skipped during recursive formatting, linting, and spell-checking.
pub const DEFAULT_SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "dist",
    ".prpl-cache",
    "prototype",
    "vendor",
    "site",
];

/// Field keys automatically redacted by `std/log` structured JSON logging.
pub const SECRET_REDACT_KEYS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "api-key",
    "apikey",
    "authorization",
    "private_key",
    "access_key",
    "client_secret",
];

/// Replacement used for a complete log field, regardless of its original type.
pub const REDACTED_LOG_VALUE: &str = "[REDACTED]";

/// Environment variable keys scrubbed from git/registry diagnostics.
pub const DEFAULT_SECRET_ENV_KEYS: &[&str] =
    &[env::GIT_TOKEN, env::REGISTRY_TOKEN, env::GITHUB_TOKEN];

/// Standard CLI exit code: success.
pub const EXIT_OK: u8 = 0;

/// Standard CLI exit code: check, test, or program failure.
pub const EXIT_FAIL: u8 = 1;

/// Standard CLI exit code: runtime fault (`F001`–`F009`).
pub const EXIT_FAULT: u8 = 2;

/// Standard CLI exit code: compile error or invalid CLI usage.
pub const EXIT_COMPILE: u8 = 3;

/// Standard CLI exit code: internal toolchain error.
pub const EXIT_INTERNAL: u8 = 4;

/// LSP `CompletionItemKind::Keyword`.
pub const LSP_KIND_KEYWORD: u32 = 14;

/// LSP `CompletionItemKind::Module`.
pub const LSP_KIND_MODULE: u32 = 9;

/// LSP `CompletionItemKind::Function`.
pub const LSP_KIND_FUNCTION: u32 = 3;

/// Protocol tags for one declaration in the editor outline and suggestion menu.
pub struct LspDeclarationKind {
    /// LSP `SymbolKind` used by `documentSymbol`.
    pub symbol: u32,
    /// LSP `CompletionItemKind` used by completion.
    pub completion: u32,
}

/// Function declaration in the outline and autocomplete.
pub const LSP_FUNCTION: LspDeclarationKind = LspDeclarationKind {
    symbol: 12,
    completion: LSP_KIND_FUNCTION,
};
/// Record or type alias in the outline and autocomplete.
pub const LSP_STRUCT: LspDeclarationKind = LspDeclarationKind {
    symbol: 23,
    completion: 22,
};
/// Enum declaration in the outline and autocomplete.
pub const LSP_ENUM: LspDeclarationKind = LspDeclarationKind {
    symbol: 10,
    completion: 13,
};

/// Return `true` if `dir_name` is in [`DEFAULT_SKIP_DIRS`].
pub fn is_skipped_dir(dir_name: &str) -> bool {
    DEFAULT_SKIP_DIRS.contains(&dir_name)
}

/// Return `true` if `key` matches a secret field that `std/log` must redact.
pub fn is_secret_log_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SECRET_REDACT_KEYS
        .iter()
        .any(|needle| lower == *needle || lower.contains(needle))
}

/// Valid memory backend identifiers supported by PRPL.
pub const VALID_BACKENDS: &[&str] = &["tree", "slab", "auto", "fixed_slab"];

/// Collect telemetry for an in-memory client without duplicating spans on stderr.
pub const OTEL_CAPTURE: &str = "capture";
