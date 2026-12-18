//! Package spelling options shared by the compiler and editor tools.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Scope toggles selecting which PRPL syntax regions are spell-checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpellScope {
    /// Check `//` comments (default `true`).
    pub check_comments: bool,
    /// Check `///` doc comments (default `true`).
    pub check_docs: bool,
    /// Check identifier word segments (default `true`).
    pub check_identifiers: bool,
}

impl Default for SpellScope {
    fn default() -> Self {
        let scope = crate::SpellScopeDefaults::default();
        Self {
            check_comments: scope.comments,
            check_docs: scope.comments,
            check_identifiers: scope.identifiers,
        }
    }
}

/// Project-level `[spell]` configuration loaded from `pkg.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpellConfig {
    /// Enable spell checking (default `true`).
    pub enabled: bool,
    /// Which syntax regions to inspect.
    #[serde(flatten)]
    pub scope: SpellScope,
    /// Additional accepted domain words (allow-list, case-insensitive).
    pub extra_words: Vec<String>,
    /// Explicitly denied words flagged even if present in the built-in dictionary (deny-list).
    pub forbidden_words: Vec<String>,
    /// Optional path to a newline-delimited project dictionary word list file.
    pub dictionary_file: Option<String>,
    /// Words explicitly ignored in this project (case-insensitive).
    pub ignore: Vec<String>,
    /// Maximum directory recursion depth (0 = unlimited).
    pub max_depth: usize,
    /// Relative path prefixes or glob patterns excluded from spell checking.
    pub exclude_paths: Vec<String>,
}

impl Default for SpellConfig {
    fn default() -> Self {
        let d = crate::SpellDefaultsConfig::default();
        Self {
            enabled: d.enabled,
            scope: SpellScope::default(),
            extra_words: d.extra_words,
            forbidden_words: d.forbidden_words,
            dictionary_file: None,
            ignore: Vec::new(),
            max_depth: d.max_depth,
            exclude_paths: d.skip_dirs.iter().map(|dir| format!("{dir}/")).collect(),
        }
    }
}

impl SpellConfig {
    /// Find the nearest package for a directory or a new document's parent.
    pub fn package_root(directory: &Path) -> Option<PathBuf> {
        std::path::absolute(directory)
            .ok()?
            .ancestors()
            .find(|ancestor| ancestor.join(prpl_constants::MANIFEST_FILE).is_file())
            .map(Path::to_owned)
    }

    /// Read the package's spelling section, including its local dictionary.
    pub fn for_package(root: &Path) -> Self {
        let manifest = root.join(prpl_constants::MANIFEST_FILE);
        let mut config = std::fs::read_to_string(manifest)
            .ok()
            .and_then(|raw| Self::from_manifest(&raw))
            .unwrap_or_default();
        config.load_dictionary_file(root);
        config
    }

    /// Read the same spelling section from an in-memory editor manifest.
    pub fn from_manifest(raw: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Settings {
            #[serde(default)]
            spell: SpellConfig,
        }
        toml::from_str::<Settings>(raw)
            .ok()
            .map(|settings| settings.spell)
    }

    /// Load additional words from `dictionary_file` relative to `base_dir` (one word per line; `#` comments ignored).
    pub fn load_dictionary_file(&mut self, base_dir: &std::path::Path) {
        let Some(rel) = self.dictionary_file.as_deref() else {
            return;
        };
        let Ok(root) = base_dir.canonicalize() else {
            return;
        };
        let Ok(path) = root.join(rel).canonicalize() else {
            return;
        };
        if path.starts_with(root) {
            self.load_explicit_dictionary(&path);
        }
    }

    /// Read a regular dictionary chosen explicitly on the command line.
    pub fn load_explicit_dictionary(&mut self, path: &Path) {
        if path.is_file()
            && let Ok(raw) = std::fs::read_to_string(path)
        {
            self.add_dictionary_words(&raw);
        }
    }

    /// Merge a dictionary, including an editor's unsaved copy.
    pub fn add_dictionary_words(&mut self, raw: &str) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            self.extra_words.push(trimmed.to_owned());
        }
    }

    /// True when `rel_path` matches any configured `exclude_paths` prefix or wildcard pattern.
    pub fn is_path_excluded(&self, rel_path: &str) -> bool {
        let norm = rel_path.replace('\\', "/");
        self.exclude_paths.iter().any(|pat| {
            let p = pat.trim().trim_start_matches("./");
            let p = p.strip_suffix("/**").unwrap_or(p);
            if p.is_empty() {
                return false;
            }
            if let Some(ext) = p.strip_prefix("*.") {
                norm.ends_with(&format!(".{ext}"))
            } else if p.ends_with('/') {
                norm.starts_with(p) || norm.contains(&format!("/{p}"))
            } else {
                norm == p || norm.starts_with(&format!("{p}/")) || norm.contains(&format!("/{p}/"))
            }
        })
    }
}
