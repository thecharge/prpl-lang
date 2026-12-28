//! Package compliance settings and the defaults for each PRPL level.

use serde::{Deserialize, Serialize};

/// Settings explicitly present in a package or workspace manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceOverrides {
    /// Minimum package statement coverage as a whole percentage.
    #[serde(default, deserialize_with = "percentage")]
    pub min_coverage: Option<u8>,
    /// Minimum mutation score as a whole percentage.
    #[serde(default, deserialize_with = "percentage")]
    pub min_mutation_score: Option<u8>,
    /// Formatting gate: `"off"`, `"warn"`, or `"error"`.
    pub format: Option<String>,
    /// Maximum function lines.
    pub max_fn_lines: Option<usize>,
    /// Maximum cyclomatic complexity.
    pub max_complexity: Option<usize>,
    /// Maximum nesting depth.
    pub max_nesting: Option<usize>,
    /// Taint analysis gate (`"off"`, `"warn"`, `"error"`).
    pub taint: Option<String>,
    /// Hardcoded secrets gate (`"error"` only).
    pub secrets: Option<String>,
    /// Weak cryptography gate (`"error"` only).
    pub weak_crypto: Option<String>,
    /// Maximum lines per source file (default 1000).
    pub max_file_lines: Option<usize>,
    /// Maximum parameters per function (default 7).
    pub max_params: Option<usize>,
    /// Maximum escape-hatch decorators per package.
    pub max_escape_hatches: Option<usize>,
}

fn stricter_gate_str(a: &str, b: &str) -> String {
    let rank = |s: &str| match s {
        "off" => 0,
        "warn" => 1,
        _ => 2,
    };
    if rank(a) >= rank(b) {
        a.to_owned()
    } else {
        b.to_owned()
    }
}

fn percentage<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<u8>, D::Error> {
    let value = u8::deserialize(input)?;
    if value > 100 {
        return Err(serde::de::Error::custom(
            prpl_diag::testing::INVALID_MINIMUM,
        ));
    }
    Ok(Some(value))
}

impl ComplianceOverrides {
    /// Combine two compliance override sets using the stricter rule for every field (`PKG7`).
    #[must_use]
    pub fn merge_stricter(&self, other: &Self) -> Self {
        let min_opt = |a: Option<usize>, b: Option<usize>| match (a, b) {
            (Some(x), Some(y)) => Some(x.min(y)),
            (Some(x), None) | (None, Some(x)) => Some(x),
            (None, None) => None,
        };
        let max_u8 = |a: Option<u8>, b: Option<u8>| match (a, b) {
            (Some(x), Some(y)) => Some(x.max(y)),
            (Some(x), None) | (None, Some(x)) => Some(x),
            (None, None) => None,
        };
        let gate = |a: Option<&str>, b: Option<&str>| match (a, b) {
            (Some(x), Some(y)) => Some(stricter_gate_str(x, y)),
            (Some(x), None) | (None, Some(x)) => Some(x.to_owned()),
            (None, None) => None,
        };
        Self {
            min_coverage: max_u8(self.min_coverage, other.min_coverage),
            min_mutation_score: max_u8(self.min_mutation_score, other.min_mutation_score),
            format: gate(self.format.as_deref(), other.format.as_deref()),
            max_fn_lines: min_opt(self.max_fn_lines, other.max_fn_lines),
            max_complexity: min_opt(self.max_complexity, other.max_complexity),
            max_nesting: min_opt(self.max_nesting, other.max_nesting),
            taint: gate(self.taint.as_deref(), other.taint.as_deref()),
            secrets: gate(self.secrets.as_deref(), other.secrets.as_deref()),
            weak_crypto: gate(self.weak_crypto.as_deref(), other.weak_crypto.as_deref()),
            max_file_lines: min_opt(self.max_file_lines, other.max_file_lines),
            max_params: min_opt(self.max_params, other.max_params),
            max_escape_hatches: min_opt(self.max_escape_hatches, other.max_escape_hatches),
        }
    }

    /// Apply only declared settings to the selected language level.
    pub fn resolve(&self, level: u8) -> ComplianceConfig {
        let defaults = ComplianceConfig::for_level(level);
        ComplianceConfig {
            format: self.format.clone().unwrap_or(defaults.format),
            max_fn_lines: self.max_fn_lines.unwrap_or(defaults.max_fn_lines),
            max_complexity: self.max_complexity.unwrap_or(defaults.max_complexity),
            max_nesting: self.max_nesting.unwrap_or(defaults.max_nesting),
            taint: self.taint.clone().unwrap_or(defaults.taint),
            secrets: self.secrets.clone().unwrap_or(defaults.secrets),
            weak_crypto: self.weak_crypto.clone().unwrap_or(defaults.weak_crypto),
            max_file_lines: self.max_file_lines.unwrap_or(defaults.max_file_lines),
            max_params: self.max_params.unwrap_or(defaults.max_params),
            max_escape_hatches: self
                .max_escape_hatches
                .unwrap_or(defaults.max_escape_hatches),
        }
    }
}

/// `[compliance]` quality and security gate configuration (`S-CMP-1..6`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceConfig {
    /// Formatting gate: `"off"`, `"warn"`, or `"error"`.
    #[serde(default = "default_gate_error")]
    pub format: String,
    /// Maximum function lines.
    #[serde(default = "default_max_fn_lines")]
    pub max_fn_lines: usize,
    /// Maximum cyclomatic complexity.
    #[serde(default = "default_max_complexity")]
    pub max_complexity: usize,
    /// Maximum nesting depth.
    #[serde(default = "default_max_nesting")]
    pub max_nesting: usize,
    /// Taint analysis gate (`"off"`, `"warn"`, `"error"`).
    #[serde(default = "default_gate_error")]
    pub taint: String,
    /// Hardcoded secrets gate (`"error"` only).
    #[serde(default = "default_gate_error")]
    pub secrets: String,
    /// Weak cryptography gate (`"error"` only).
    #[serde(default = "default_gate_error")]
    pub weak_crypto: String,
    /// Maximum lines per source file (default 1000).
    #[serde(default = "default_max_file_lines")]
    pub max_file_lines: usize,
    /// Maximum parameters per function (default 7).
    #[serde(default = "default_max_params")]
    pub max_params: usize,
    /// Maximum escape-hatch decorators per package.
    #[serde(default = "default_max_escape_hatches")]
    pub max_escape_hatches: usize,
}

impl Default for ComplianceConfig {
    fn default() -> Self {
        Self {
            format: default_gate_error(),
            max_fn_lines: default_max_fn_lines(),
            max_complexity: default_max_complexity(),
            max_nesting: default_max_nesting(),
            taint: default_gate_error(),
            secrets: default_gate_error(),
            weak_crypto: default_gate_error(),
            max_file_lines: default_max_file_lines(),
            max_params: default_max_params(),
            max_escape_hatches: default_max_escape_hatches(),
        }
    }
}

fn default_gate_error() -> String {
    "error".to_owned()
}
const fn default_max_fn_lines() -> usize {
    60
}
const fn default_max_complexity() -> usize {
    12
}
const fn default_max_nesting() -> usize {
    4
}
pub(super) const fn default_max_file_lines() -> usize {
    1_000
}
pub(super) const fn default_max_params() -> usize {
    7
}
const fn default_max_escape_hatches() -> usize {
    10
}

impl ComplianceConfig {
    /// Resolve settings from Rust callers using the original value-only API.
    /// Manifest readers use sparse overrides and preserve every declared value.
    #[must_use]
    pub fn legacy_at_level(&self, level: u8) -> Self {
        let baseline = Self::default();
        let defaults = Self::for_level(level);
        let select = |value, prior, fallback| if value == prior { fallback } else { value };
        Self {
            max_fn_lines: select(
                self.max_fn_lines,
                baseline.max_fn_lines,
                defaults.max_fn_lines,
            ),
            max_complexity: select(
                self.max_complexity,
                baseline.max_complexity,
                defaults.max_complexity,
            ),
            max_nesting: select(self.max_nesting, baseline.max_nesting, defaults.max_nesting),
            max_escape_hatches: select(
                self.max_escape_hatches,
                baseline.max_escape_hatches,
                defaults.max_escape_hatches,
            ),
            max_file_lines: select(
                self.max_file_lines,
                baseline.max_file_lines,
                defaults.max_file_lines,
            ),
            max_params: select(self.max_params, baseline.max_params, defaults.max_params),
            taint: if self.taint == baseline.taint {
                defaults.taint
            } else {
                self.taint.clone()
            },
            ..self.clone()
        }
    }

    /// Relax readability/style lints (`E017`) for generated code while keeping all safety
    /// diagnostics (`E005`/`E010`/`E012`/`E015`/`E016`/`E035`/`E036`/`E046`/`E049`) strictly active.
    #[must_use]
    pub fn with_style_lints_relaxed(mut self) -> Self {
        self.max_fn_lines = usize::MAX;
        self.max_complexity = usize::MAX;
        self.max_nesting = usize::MAX;
        self.max_file_lines = usize::MAX;
        self.max_params = usize::MAX;
        self
    }

    /// Return the effective defaults for a program without package overrides.
    pub fn for_level(level: u8) -> Self {
        match level {
            1 => Self {
                max_fn_lines: usize::MAX,
                max_complexity: usize::MAX,
                max_nesting: usize::MAX,
                max_file_lines: usize::MAX,
                max_params: usize::MAX,
                max_escape_hatches: usize::MAX,
                taint: "warn".to_owned(),
                ..Self::default()
            },
            3 => Self {
                max_fn_lines: 50,
                max_complexity: 10,
                max_nesting: 3,
                max_escape_hatches: 3,
                ..Self::default()
            },
            _ => Self::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_round_trip_preserves_explicit_defaults_and_omissions() {
        let fields: ComplianceOverrides =
            toml::from_str("max_complexity = 12\ntaint = 'error'").unwrap();
        let saved = toml::to_string(&fields).unwrap();
        let restored: ComplianceOverrides = toml::from_str(&saved).unwrap();
        assert_eq!(restored, fields);
        for level in [1, 3] {
            let policy = restored.resolve(level);
            assert_eq!(policy.taint, "error");
            assert_eq!(policy.max_complexity, 12);
            assert_eq!(
                policy.max_fn_lines,
                ComplianceConfig::for_level(level).max_fn_lines
            );
        }
        assert_eq!(ComplianceOverrides::default().resolve(1).taint, "warn");
    }
}
