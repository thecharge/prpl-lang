//! `pkg.toml` manifest parser and validator (`E050`, `S-PKG-1..29`).

use prpl_diag::{Diagnostic, check_ste_sentence};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Complete parsed `pkg.toml` manifest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Optional `[package]` metadata (omitted only in virtual workspaces).
    pub package: Option<PackageMeta>,
    /// Optional `[release]` branch, channel, tag, and changelog policy.
    #[serde(default)]
    pub release: ReleasePolicy,
    /// Optional `[licenses]` transitive license allowance policy.
    #[serde(default)]
    pub licenses: LicensePolicy,
    /// Optional `[memory]` package memory-approach contract.
    #[serde(default)]
    pub memory: MemoryContract,
    /// Optional `[capabilities]` required OS/runtime capabilities.
    #[serde(default)]
    pub capabilities: Capabilities,
    /// Optional `[compliance]` static gate configuration.
    #[serde(default)]
    pub compliance: ComplianceConfig,
    /// Direct dependencies declared under `[dependencies]`.
    #[serde(default)]
    pub dependencies: BTreeMap<String, DepSpec>,
    /// Audited direct or transitive version freezes under `[[freeze]]`.
    #[serde(default)]
    pub freeze: Vec<FreezeRule>,
    /// Named private/public registry endpoints under `[registries]`.
    #[serde(default)]
    pub registries: BTreeMap<String, String>,
    /// Optional air-gapped or enterprise URL mirror rewrites under `[mirrors]`.
    #[serde(default)]
    pub mirrors: BTreeMap<String, String>,
    /// Safe environment-variable authentication bindings under `[auth.<name>]`
    /// (stores env var NAMES only — raw tokens are rejected with `E035`).
    #[serde(default)]
    pub auth: BTreeMap<String, AuthEnvConfig>,
    /// Optional `[build]` default backend and compilation settings.
    #[serde(default)]
    pub build: BuildConfig,
    /// Optional `[spell]` built-in spell checker dictionary and exclusion settings.
    #[serde(default)]
    pub spell: prpl_spell::SpellConfig,
    /// Optional `[workspace]` monorepo configuration.
    pub workspace: Option<WorkspaceConfig>,
}

/// Safe environment-variable authentication configuration (`[auth.<name>]`).
///
/// Only environment variable NAMES (`[A-Z_][A-Z0-9_]*`) are allowed here.
/// Actual secrets must stay in process environment variables or OS keychains.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthEnvConfig {
    /// Environment variable holding a Git/registry Bearer or HTTPS token (e.g. `"PRPL_GIT_TOKEN"`).
    pub token_env: Option<String>,
    /// Environment variable holding the path to a private SSH key file (e.g. `"PRPL_SSH_KEY"`).
    pub ssh_key_env: Option<String>,
    /// Environment variable holding an optional client mTLS certificate path.
    pub tls_cert_env: Option<String>,
    /// Environment variable holding an optional client mTLS private key path.
    pub tls_key_env: Option<String>,
    /// Environment variable holding an optional custom CA bundle path.
    pub tls_ca_env: Option<String>,
}

/// Optional `[build]` manifest section for default backend selection.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildConfig {
    /// Default backend adapter (`"c11"`, `"llvm"`, `"cranelift"`, `"gpu"`, or `"wasm-lite"`).
    pub backend: Option<String>,
}

/// `[package]` metadata section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageMeta {
    /// Package name.
    pub name: String,
    /// Strict `SemVer` 2.0.0 version string.
    pub version: String,
    /// Compatible PRPL compiler/spec version range (e.g. `">=1.0, <2.0"`).
    pub prpl: Option<String>,
    /// Progressive language level (`1`, `2`, or `3`).
    #[serde(default = "default_level")]
    pub level: u8,
    /// Explicit package owner (individual, team, or organization).
    pub owner: Option<String>,
    /// Plain-English description (<= 20 words per sentence).
    pub description: Option<String>,
    /// Exact package-root files to publish instead of the default source list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include: Option<Vec<String>>,
    /// Exact package-root files to omit from publication.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
    /// Optional README relative path.
    pub readme: Option<String>,
    /// Strict SPDX license expression (e.g. `"MIT"` or `"MIT OR Apache-2.0"`).
    pub license: Option<String>,
    /// Optional relative path to license text file inside package tree.
    pub license_file: Option<String>,
    /// Optional source repository URL.
    pub repository: Option<String>,
    /// Optional project homepage URL.
    pub homepage: Option<String>,
    /// Optional discovery keywords.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Optional discovery categories.
    #[serde(default)]
    pub categories: Vec<String>,
    /// Optional deprecation message surfaced by `prpl check`.
    pub deprecated: Option<String>,
    /// Structured authors list (`[[package.authors]]`).
    #[serde(default)]
    pub authors: Vec<Author>,
    /// Structured maintainers list (`[[package.maintainers]]`).
    #[serde(default)]
    pub maintainers: Vec<Author>,
    /// Cryptographic provenance settings (`[package.provenance]`).
    pub provenance: Option<Provenance>,
}

const fn default_level() -> u8 {
    1
}

/// Structured author or maintainer entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    /// Display name.
    pub name: String,
    /// Contact email.
    pub email: Option<String>,
    /// Optional website or profile URL.
    pub url: Option<String>,
    /// Role: `"owner"`, `"creator"`, `"maintainer"`, or `"contributor"`.
    pub role: Option<String>,
}

/// `[package.provenance]` signing and clean-git requirements.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// Signing provider: `"sigstore"`, `"ssh"`, or `"gpg"`.
    pub signing: Option<String>,
    /// Require clean git working tree when publishing or auto-versioning.
    #[serde(default)]
    pub require_clean_git: bool,
}

/// `[release]` branch, channel, tag, and auto-version policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleasePolicy {
    /// Default primary branch for stable releases.
    #[serde(default = "default_main_branch")]
    pub default_branch: String,
    /// Allowed stable/LTS release branch patterns (e.g. `["main", "release/*"]`).
    #[serde(default = "default_release_branches")]
    pub release_branches: Vec<String>,
    /// Allowed prerelease branch patterns (e.g. `["next", "dev"]`).
    #[serde(default)]
    pub prerelease_branches: Vec<String>,
    /// Permitted release channels.
    #[serde(default = "default_channels")]
    pub channels: Vec<String>,
    /// Git tag template (`"v{version}"` or `"{name}@v{version}"`).
    #[serde(default = "default_tag_format")]
    pub tag_format: String,
    /// Auto-versioning mode (`"compiler"` or `"manual"`).
    #[serde(default = "default_auto_version")]
    pub auto_version: String,
    /// Path to generated changelog file.
    #[serde(default = "default_changelog")]
    pub changelog: String,
    /// Whether git tags must be cryptographically signed.
    #[serde(default)]
    pub sign_tags: bool,
}

impl Default for ReleasePolicy {
    fn default() -> Self {
        Self {
            default_branch: default_main_branch(),
            release_branches: default_release_branches(),
            prerelease_branches: Vec::new(),
            channels: default_channels(),
            tag_format: default_tag_format(),
            auto_version: default_auto_version(),
            changelog: default_changelog(),
            sign_tags: false,
        }
    }
}

fn default_main_branch() -> String {
    "main".to_owned()
}
fn default_release_branches() -> Vec<String> {
    vec!["main".to_owned()]
}
fn default_channels() -> Vec<String> {
    vec![
        "stable".to_owned(),
        "rc".to_owned(),
        "beta".to_owned(),
        "alpha".to_owned(),
    ]
}
fn default_tag_format() -> String {
    "v{version}".to_owned()
}
fn default_auto_version() -> String {
    "compiler".to_owned()
}
fn default_changelog() -> String {
    "CHANGELOG.md".to_owned()
}

/// `[licenses]` transitive dependency license policy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicensePolicy {
    /// Allowed SPDX license identifiers/expressions.
    #[serde(default)]
    pub allow: Vec<String>,
    /// Explicitly prohibited SPDX license identifiers.
    #[serde(default)]
    pub deny: Vec<String>,
    /// Whether packages missing a valid `license` field are permitted (default `false`).
    #[serde(default)]
    pub allow_unlicensed: bool,
    /// Explicit audited exceptions with mandatory reason.
    #[serde(default)]
    pub exceptions: Vec<LicenseException>,
}

/// One audited `[licenses]` exception entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseException {
    /// Package identity (e.g. `"legacy@1"`).
    pub package: String,
    /// SPDX license expression granted an exception.
    pub license: String,
    /// Mandatory plain-English reason (<= 20 words/sentence).
    pub reason: String,
}

/// Package-level `[memory]` contract (`E049`, `W002`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryContract {
    /// Advisory preferred backend (`"tree"`, `"slab"`, `"auto"`, `"fixed_slab"`).
    pub preferred: Option<String>,
    /// Explicit list of supported backends.
    #[serde(default = "default_supported_backends")]
    pub supported: Vec<String>,
    /// Whether the package satisfies `S-MEM-20` zero-storage rules.
    #[serde(default = "default_true")]
    pub zero_storage_safe: bool,
    /// Spill policy: `"allow"`, `"forbid"`, or `"pin_only"`.
    #[serde(default = "default_spill_allow")]
    pub spill_policy: String,
    /// Required pointer width: `"32"`, `"64"`, or `"any"`.
    #[serde(default = "default_pointer_any")]
    pub pointer_bits: PointerBits,
    /// Isolation mode: `"shared_owner_table"` or `"isolated_arena"`.
    #[serde(default = "default_isolation")]
    pub isolation: String,
}

impl Default for MemoryContract {
    fn default() -> Self {
        Self {
            preferred: None,
            supported: default_supported_backends(),
            zero_storage_safe: true,
            spill_policy: default_spill_allow(),
            pointer_bits: default_pointer_any(),
            isolation: default_isolation(),
        }
    }
}

/// Pointer width requirement accepting integer `32`/`64` or `"any"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PointerBits {
    /// Numeric width (`32` or `64`).
    Bits(u8),
    /// String form (`"any"`, `"32"`, `"64"`).
    Mode(String),
}

impl PointerBits {
    /// Normalize to `Some(32)`, `Some(64)`, or `None` for `"any"`.
    pub fn normalized(&self) -> Result<Option<u8>, String> {
        match self {
            Self::Bits(32) => Ok(Some(32)),
            Self::Bits(64) => Ok(Some(64)),
            Self::Bits(other) => Err(format!("{other}")),
            Self::Mode(s) if s == "any" => Ok(None),
            Self::Mode(s) if s == "32" => Ok(Some(32)),
            Self::Mode(s) if s == "64" => Ok(Some(64)),
            Self::Mode(other) => Err(other.clone()),
        }
    }
}

fn default_supported_backends() -> Vec<String> {
    vec!["tree".to_owned(), "slab".to_owned(), "auto".to_owned()]
}
const fn default_true() -> bool {
    true
}
fn default_spill_allow() -> String {
    "allow".to_owned()
}
fn default_pointer_any() -> PointerBits {
    PointerBits::Mode("any".to_owned())
}
fn default_isolation() -> String {
    "shared_owner_table".to_owned()
}

/// `[capabilities]` manifest declaration (`S-PKG-26..29`).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Filesystem level: `"none"`, `"read"`, or `"write"`.
    #[serde(default = "default_fs_none")]
    pub fs: String,
    /// Network access permission.
    #[serde(default)]
    pub net: bool,
    /// Subprocess execution permission.
    #[serde(default)]
    pub exec: bool,
    /// Environment variable read permission.
    #[serde(default)]
    pub env: bool,
    /// Foreign C FFI permission.
    #[serde(default)]
    pub ffi: bool,
    /// GPU compute permission.
    #[serde(default)]
    pub gpu: bool,
    /// Distributed `@stage` network permission.
    #[serde(default)]
    pub stage: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            fs: default_fs_none(),
            net: false,
            exec: false,
            env: false,
            ffi: false,
            gpu: false,
            stage: false,
        }
    }
}

fn default_fs_none() -> String {
    "none".to_owned()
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
    80
}
const fn default_max_complexity() -> usize {
    15
}
const fn default_max_nesting() -> usize {
    4
}
const fn default_max_file_lines() -> usize {
    1_000
}
const fn default_max_params() -> usize {
    7
}
const fn default_max_escape_hatches() -> usize {
    5
}

/// One entry in `[dependencies]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DepSpec {
    /// Short version string (e.g. `csv = "1.4.0"`).
    Simple(String),
    /// Detailed dependency table.
    Detailed(Box<DetailedDep>),
}

impl DepSpec {
    /// Normalize into a `DetailedDep` view.
    pub fn detailed(&self) -> DetailedDep {
        match self {
            Self::Simple(v) => DetailedDep {
                version: Some(v.clone()),
                ..DetailedDep::default()
            },
            Self::Detailed(d) => (**d).clone(),
        }
    }
}

/// Detailed dependency specification supporting registry, path, git, attenuation, and freeze.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetailedDep {
    /// Minimum `SemVer` version string.
    pub version: Option<String>,
    /// Local filesystem path.
    pub path: Option<String>,
    /// Named private/public registry key from `[registries]`.
    pub registry: Option<String>,
    /// Git repository URL (HTTPS/SSH/local path).
    pub git: Option<String>,
    /// Git branch name.
    pub branch: Option<String>,
    /// Git tag name.
    pub tag: Option<String>,
    /// Exact git commit SHA.
    pub rev: Option<String>,
    /// Git release selector (`"v2.1.0"`, `"latest-stable"`, `"rc"`).
    pub release: Option<String>,
    /// Monorepo subdirectory inside git repository.
    pub subdir: Option<String>,
    /// Attenuated capability grant for this dependency (`S-PKG-28`).
    pub capabilities: Option<Capabilities>,
    /// Whether this dependency is frozen to its exact `version` (`E053`).
    #[serde(default)]
    pub freeze: bool,
    /// Mandatory plain-English reason when `freeze = true`.
    pub reason: Option<String>,
    /// Optional issue tracker reference for the freeze.
    pub issue: Option<String>,
}

/// Audited version freeze rule (`[[freeze]]` or `[workspace.freeze]`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreezeRule {
    /// Package identity (e.g. `"tls@1"` or `"tls"`).
    pub package: String,
    /// Exact frozen `SemVer` version.
    pub version: String,
    /// Mandatory plain-English reason (<= 20 words/sentence).
    pub reason: String,
    /// Optional issue tracker link/number.
    pub issue: Option<String>,
}

/// `[workspace]` monorepo configuration (`S-PKG-22..25`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceConfig {
    /// Relative paths of workspace member packages.
    #[serde(default)]
    pub members: Vec<String>,
    /// Non-loosening workspace compliance floor.
    pub compliance: Option<ComplianceConfig>,
    /// Non-loosening workspace license policy.
    pub licenses: Option<LicensePolicy>,
    /// Workspace-wide audited version freezes.
    #[serde(default)]
    pub freeze: Vec<FreezeRule>,
}

/// Context passed when validating publish/release metadata.
#[derive(Debug, Clone, Default)]
pub struct ValidationContext<'a> {
    /// Directory containing `pkg.toml` (used to verify `license_file`).
    pub pkg_dir: Option<&'a Path>,
    /// True when running `prpl publish` or `prpl version --auto`.
    pub publish_mode: bool,
    /// Active git branch name (checked against `[release]` when set).
    pub git_branch: Option<&'a str>,
    /// Target release channel (`"stable"`, `"rc"`, `"beta"`, `"alpha"`).
    pub release_channel: Option<&'a str>,
    /// Whether the git working tree is clean.
    pub git_clean: Option<bool>,
}

/// Parse `pkg.toml` from TOML text and reject option-injection URLs/refs.
pub fn parse_manifest(toml_src: &str, file: &str) -> crate::PkgResult<Manifest> {
    let manifest: Manifest = toml::from_str(toml_src).map_err(|err| {
        Box::new(Diagnostic::error(
            "E050",
            file,
            1,
            "invalid pkg.toml syntax",
            format!("Could not parse pkg.toml: {err}."),
            "Fix the TOML syntax in pkg.toml.",
        ))
    })?;
    reject_option_injection_urls(&manifest, file)?;
    Ok(manifest)
}

fn reject_option_injection_urls(manifest: &Manifest, file: &str) -> crate::PkgResult<()> {
    let check_url = |field: &str, val: &str| -> crate::PkgResult<()> {
        if val.trim_start().starts_with('-') {
            return Err(Box::new(e050(
                file,
                format!("unsafe option-like value in {field}: '{val}'"),
                "URLs and git selectors must not start with '-' to prevent option injection.",
                "Use an explicit https://, ssh://, or safe relative path.",
            )));
        }
        if crate::fetch::has_embedded_url_credentials(val) {
            return Err(Box::new(Diagnostic::error(
                "E035",
                file,
                1,
                format!("embedded credentials forbidden in {field}"),
                "URLs in pkg.toml must never embed usernames, passwords, or tokens.",
                "Remove user:token@ from the URL and configure [auth] token_env or PRPL_GIT_TOKEN.",
            )));
        }
        Ok(())
    };
    if let Some(pkg) = &manifest.package {
        if let Some(url) = &pkg.repository {
            check_url("package.repository", url)?;
        }
        if let Some(url) = &pkg.homepage {
            check_url("package.homepage", url)?;
        }
    }
    for (name, url) in &manifest.registries {
        check_url(&format!("registries.{name}"), url)?;
    }
    for (from_url, to_url) in &manifest.mirrors {
        check_url("mirrors.key", from_url)?;
        check_url(&format!("mirrors.{from_url}"), to_url)?;
    }
    for (name, dep) in &manifest.dependencies {
        let d = dep.detailed();
        for (sub, opt) in [
            ("git", &d.git),
            ("branch", &d.branch),
            ("tag", &d.tag),
            ("rev", &d.rev),
        ] {
            if let Some(v) = opt {
                check_url(&format!("dependencies.{name}.{sub}"), v)?;
            }
        }
    }
    for (name, auth) in &manifest.auth {
        for (sub, opt) in [
            ("token_env", &auth.token_env),
            ("ssh_key_env", &auth.ssh_key_env),
            ("tls_cert_env", &auth.tls_cert_env),
            ("tls_key_env", &auth.tls_key_env),
            ("tls_ca_env", &auth.tls_ca_env),
        ] {
            if let Some(var_name) = opt
                && !is_valid_env_var_name(var_name)
            {
                return Err(Box::new(Diagnostic::error(
                    "E035",
                    file,
                    1,
                    format!("invalid env var name in auth.{name}.{sub}"),
                    "Auth fields must hold an uppercase environment variable NAME, never a raw secret.",
                    "Set this field to a variable name like \"PRPL_GIT_TOKEN\".",
                )));
            }
        }
    }
    Ok(())
}

fn is_valid_env_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_uppercase() || first == '_')
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Load and parse `pkg.toml` from `dir`.
pub fn load_manifest(dir: &Path) -> crate::PkgResult<Manifest> {
    let path = dir.join("pkg.toml");
    let display = path.display().to_string();
    let src = fs::read_to_string(&path).map_err(|_| {
        Box::new(Diagnostic::error(
            "E050",
            &display,
            1,
            "cannot read pkg.toml",
            "No readable pkg.toml exists in this folder.",
            "Create a valid pkg.toml file in the package root.",
        ))
    })?;
    parse_manifest(&src, &display)
}

/// Validate `Manifest` metadata, `SemVer`, SPDX, STE description, and `[release]` rules (`E050`).
pub fn validate_manifest(
    manifest: &Manifest,
    file: &str,
    ctx: &ValidationContext<'_>,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let Some(pkg) = &manifest.package else {
        if manifest.workspace.is_none() {
            diags.push(e050(
                file,
                "missing [package] section",
                "A pkg.toml must define [package] or [workspace].",
                "Add a [package] table with name and version.",
            ));
        }
        return diags;
    };

    validate_identity_and_version(pkg, file, &mut diags);
    validate_description_and_license(pkg, file, ctx, &mut diags);
    validate_authors_and_provenance(pkg, file, ctx, &mut diags);
    validate_release_policy(&manifest.release, file, ctx, &mut diags);
    validate_compliance_policy(&manifest.compliance, file, &mut diags);
    diags
}

fn validate_compliance_policy(
    compliance: &ComplianceConfig,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if compliance.secrets != "error" {
        diags.push(e050(
            file,
            format!("compliance.secrets cannot be '{}'", compliance.secrets),
            "Hardcoded secret detection (E035) is a non-overridable security invariant.",
            "Set compliance.secrets = \"error\" or remove the override.",
        ));
    }
    if compliance.weak_crypto != "error" {
        diags.push(e050(
            file,
            format!(
                "compliance.weak_crypto cannot be '{}'",
                compliance.weak_crypto
            ),
            "Weak cryptography detection (E036) is a non-overridable security invariant.",
            "Set compliance.weak_crypto = \"error\" or remove the override.",
        ));
    }
}

fn validate_identity_and_version(pkg: &PackageMeta, file: &str, diags: &mut Vec<Diagnostic>) {
    if pkg.name.trim().is_empty()
        || !pkg
            .name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        diags.push(e050(
            file,
            "invalid package name",
            "Package names use lowercase ASCII letters, digits, hyphens, or underscores.",
            "Set package.name to a lowercase ASCII identifier.",
        ));
    }
    if Version::parse(&pkg.version).is_err() {
        diags.push(e050(
            file,
            format!("invalid SemVer version '{}'", pkg.version),
            "Package versions must follow strict SemVer 2.0.0.",
            "Write a version like \"1.0.0\".",
        ));
    }
    if let Some(range) = &pkg.prpl
        && VersionReq::parse(range).is_err()
    {
        diags.push(e050(
            file,
            format!("invalid prpl spec range '{range}'"),
            "The prpl field must be a valid SemVer requirement.",
            "Write a range like \">=1.0, <2.0\".",
        ));
    }
    if !(1..=3).contains(&pkg.level) {
        diags.push(e050(
            file,
            format!("invalid language level {}", pkg.level),
            "PRPL supports only levels 1, 2, or 3.",
            "Set package.level to 1, 2, or 3.",
        ));
    }
    if let Some(notice) = &pkg.deprecated
        && !notice.trim().is_empty()
    {
        diags.push(Diagnostic::warning(
            "W001",
            file,
            1,
            format!("package '{}' is deprecated", pkg.name),
            notice.clone(),
            "Upgrade to the recommended replacement package.",
        ));
    }
}

fn validate_description_and_license(
    pkg: &PackageMeta,
    file: &str,
    ctx: &ValidationContext<'_>,
    diags: &mut Vec<Diagnostic>,
) {
    match &pkg.description {
        Some(desc) if !desc.trim().is_empty() => {
            if let Err(words) = check_plain_english_sentences(desc) {
                diags.push(e050(
                    file,
                    format!("description sentence has {words} words"),
                    "Package descriptions must obey the 20-word plain-English limit.",
                    "Shorten each description sentence to 20 words or fewer.",
                ));
            }
        }
        _ if ctx.publish_mode => diags.push(e050(
            file,
            "missing package description",
            "Publishable packages require a plain-English description.",
            "Add a short description field under [package].",
        )),
        _ => {}
    }

    match &pkg.license {
        Some(expr) if !expr.trim().is_empty() => {
            if spdx::Expression::parse(expr).is_err() {
                diags.push(e050(
                    file,
                    format!("invalid SPDX license '{expr}'"),
                    "The license field must be a valid SPDX expression.",
                    "Use a valid SPDX expression such as \"MIT\".",
                ));
            }
        }
        _ if ctx.publish_mode => diags.push(e050(
            file,
            "missing SPDX license",
            "Publishable packages require an explicit SPDX license.",
            "Set license = \"MIT\" under [package].",
        )),
        _ => {}
    }

    if let (Some(lic_file), Some(dir)) = (&pkg.license_file, ctx.pkg_dir)
        && !dir.join(lic_file).is_file()
    {
        diags.push(e050(
            file,
            format!("missing license_file '{lic_file}'"),
            "The declared license file does not exist in the package.",
            "Add the license file or fix package.license_file.",
        ));
    }
}

fn validate_authors_and_provenance(
    pkg: &PackageMeta,
    file: &str,
    ctx: &ValidationContext<'_>,
    diags: &mut Vec<Diagnostic>,
) {
    if ctx.publish_mode && pkg.owner.as_deref().unwrap_or("").trim().is_empty() {
        diags.push(e050(
            file,
            "missing package owner",
            "Publishable packages require an explicit owner.",
            "Set package.owner to a person, team, or organization.",
        ));
    }
    if ctx.publish_mode && pkg.authors.is_empty() && pkg.maintainers.is_empty() {
        diags.push(e050(
            file,
            "missing package authors",
            "Publishable packages require at least one author or maintainer.",
            "Add a [[package.authors]] entry with a name.",
        ));
    }
    for author in pkg.authors.iter().chain(&pkg.maintainers) {
        if author.name.trim().is_empty() {
            diags.push(e050(
                file,
                "author entry has empty name",
                "Every author or maintainer must include a name.",
                "Set the name field on every author entry.",
            ));
        }
        if let Some(role) = &author.role
            && !matches!(
                role.as_str(),
                "owner" | "creator" | "maintainer" | "contributor"
            )
        {
            diags.push(e050(
                file,
                format!("unknown author role '{role}'"),
                "Valid roles are owner, creator, maintainer, or contributor.",
                "Change author role to a supported value.",
            ));
        }
    }
    if let Some(prov) = &pkg.provenance {
        if let Some(signing) = &prov.signing
            && !matches!(signing.as_str(), "sigstore" | "ssh" | "gpg")
        {
            diags.push(e050(
                file,
                format!("unknown signing mode '{signing}'"),
                "Supported signing modes are sigstore, ssh, and gpg.",
                "Set provenance.signing to sigstore, ssh, or gpg.",
            ));
        }
        if ctx.publish_mode && prov.require_clean_git && ctx.git_clean == Some(false) {
            diags.push(e050(
                file,
                "git working tree is dirty",
                "Package provenance requires a clean git working tree.",
                "Commit or discard local changes before publishing.",
            ));
        }
    }
}

fn validate_release_policy(
    rel: &ReleasePolicy,
    file: &str,
    ctx: &ValidationContext<'_>,
    diags: &mut Vec<Diagnostic>,
) {
    if !rel.tag_format.contains("{version}") {
        diags.push(e050(
            file,
            "release tag_format missing {version}",
            "Tag templates must include the {version} placeholder.",
            "Set release.tag_format to \"v{version}\" or \"{name}@v{version}\".",
        ));
    }
    if !matches!(rel.auto_version.as_str(), "compiler" | "manual") {
        diags.push(e050(
            file,
            format!("invalid auto_version mode '{}'", rel.auto_version),
            "Auto-versioning supports only compiler or manual mode.",
            "Set release.auto_version to \"compiler\" or \"manual\".",
        ));
    }
    if let (Some(branch), Some(channel)) = (ctx.git_branch, ctx.release_channel) {
        if !rel.channels.iter().any(|c| c == channel) {
            diags.push(e050(
                file,
                format!("release channel '{channel}' is not allowed"),
                "This channel is absent from [release] channels.",
                "Use an allowed channel or update [release].",
            ));
            return;
        }
        let allowed_patterns = if channel == "stable" || rel.prerelease_branches.is_empty() {
            &rel.release_branches
        } else {
            &rel.prerelease_branches
        };
        if !allowed_patterns
            .iter()
            .any(|pat| branch_matches(pat, branch))
        {
            diags.push(e050(
                file,
                format!("branch '{branch}' cannot release '{channel}'"),
                "The current git branch violates [release] branch policy.",
                "Switch to an allowed release branch before releasing.",
            ));
        }
    }
}

/// Glob-lite branch matcher supporting exact names and trailing `*` wildcards.
pub fn branch_matches(pattern: &str, branch: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix('*') {
        branch.starts_with(prefix)
    } else {
        pattern == branch
    }
}

/// Validate every sentence in `text` obeys the 20-word STE ceiling (`S-DOC-3`).
pub fn check_plain_english_sentences(text: &str) -> Result<(), usize> {
    for raw in text.split(['.', '!', '?']) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        check_ste_sentence(trimmed)?;
    }
    Ok(())
}

fn e050(
    file: &str,
    msg: impl Into<String>,
    why: impl Into<String>,
    fix: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error("E050", file, 1, msg, why, fix)
}
