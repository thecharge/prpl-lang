//! Package manifest schemas and defaults.

pub use crate::compliance::{ComplianceConfig, ComplianceOverrides};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Execution settings for source directories, including unpublished local programs.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RuntimeSettings {
    /// Optional local identity. Publishing uses the complete package metadata.
    pub package: Option<RuntimeIdentity>,
    /// Validate importer grants even for unpublished local packages.
    #[serde(default)]
    pub dependencies: BTreeMap<String, DepSpec>,
    /// Validate source declarations before any dependency resolution.
    #[serde(default)]
    pub registries: BTreeMap<String, RegistrySpec>,
    /// Optional source rewrites.
    #[serde(default)]
    pub mirrors: BTreeMap<String, String>,
    /// Environment binding names for authenticated sources.
    #[serde(default)]
    pub auth: BTreeMap<String, AuthEnvConfig>,
    /// Optional memory contract.
    #[serde(default)]
    pub memory: MemoryContract,
    /// A missing network grant never authorizes an NTP request.
    #[serde(default)]
    pub capabilities: Capabilities,
    /// No implicit time server.
    pub ntp: Option<crate::ntp::Endpoint>,
    /// Local compliance checks.
    #[serde(default)]
    pub compliance: ComplianceOverrides,
    /// Optional `[security]` cryptographic profile (`"standard"`, `"pqc-hybrid"`, `"pqc-cnsa2"`).
    #[serde(default)]
    pub security: SecurityConfig,
    /// Optional `[quality]` profile and architectural layer rules.
    #[serde(default)]
    pub quality: crate::quality::QualityConfig,
    /// Optional `[graph]` hypergraph debt advisor thresholds.
    #[serde(default)]
    pub graph: crate::graph_advisory::GraphConfig,
    /// Optional `[lsp]` incremental advisory configuration.
    #[serde(default)]
    pub lsp: crate::graph_advisory::LspConfig,
    /// Optional `[mutation]` configuration.
    #[serde(default)]
    pub mutation: Option<MutationConfig>,
}

/// The runtime needs the owner name without a publishing version.
#[derive(Debug, Clone, Deserialize)]
pub struct RuntimeIdentity {
    /// A source file relative to the package root.
    pub entry: Option<String>,
    /// Local package name for backend assignment.
    pub name: Option<String>,
    /// Optional `SemVer` 2.0.0 version string.
    pub version: Option<String>,
    /// Optional package edition.
    pub edition: Option<String>,
    /// Optional compatible PRPL compiler/spec version range.
    pub prpl: Option<String>,
    /// Optional progressive language level (`1`, `2`, or `3`).
    pub level: Option<u8>,
    /// Repository location, if supplied.
    pub repository: Option<String>,
    /// Project homepage, if supplied.
    pub homepage: Option<String>,
}

impl RuntimeSettings {
    /// Owner override followed by the cluster's backend.
    pub fn assigned<'a>(&self, cluster: &'a crate::cluster::ClusterConfig) -> &'a str {
        self.package
            .as_ref()
            .and_then(|p| p.name.as_ref())
            .and_then(|name| cluster.memory.packages.get(name))
            .unwrap_or(&cluster.memory.backend)
    }
}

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
    /// Optional host-first wall clock sampling policy. Absence disables network time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ntp: Option<crate::ntp::Endpoint>,
    /// Optional `[compliance]` static gate configuration.
    #[serde(default)]
    pub compliance: ComplianceOverrides,
    /// Optional `[security]` cryptographic profile (`"standard"`, `"pqc-hybrid"`, `"pqc-cnsa2"`).
    #[serde(default)]
    pub security: SecurityConfig,
    /// Optional `[quality]` profile thresholds and architectural layer rules.
    #[serde(default)]
    pub quality: crate::quality::QualityConfig,
    /// Optional `[graph]` hypergraph debt advisor thresholds.
    #[serde(default)]
    pub graph: crate::graph_advisory::GraphConfig,
    /// Optional `[lsp]` incremental advisory configuration.
    #[serde(default)]
    pub lsp: crate::graph_advisory::LspConfig,
    /// Direct dependencies declared under `[dependencies]`.
    #[serde(default)]
    pub dependencies: BTreeMap<String, DepSpec>,
    /// Audited direct or transitive version freezes under `[[freeze]]`.
    #[serde(default)]
    pub freeze: Vec<FreezeRule>,
    /// Named private/public registry endpoints under `[registries]` or `[registries.<name>]`.
    #[serde(default)]
    pub registries: BTreeMap<String, RegistrySpec>,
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
    pub spell: crate::spell::SpellConfig,
    /// Optional `[mutation]` test exclusion settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutation: Option<MutationConfig>,
    /// Optional `[ui]` design system and template asset settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<UiConfig>,
    /// Optional `[workspace]` monorepo configuration.
    pub workspace: Option<WorkspaceConfig>,
}

/// Optional `[security]` manifest section for CNSA 2.0 / post-quantum crypto-agility profiles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityConfig {
    /// Cryptographic policy profile: `"standard"`, `"pqc-hybrid"`, or `"pqc-cnsa2"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crypto_profile: Option<String>,
}

/// Optional `[ui]` manifest section for design tokens and UI template assets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiConfig {
    /// Directory containing reusable UI templates and stylesheets (e.g. `assets/ui`).
    #[serde(default)]
    pub assets_dir: Option<String>,
    /// Path to DTCG JSON design tokens (e.g. `assets/ui/tokens.json`).
    #[serde(default)]
    pub tokens: Option<String>,
    /// Default UI theme (`dark` or `light`).
    #[serde(default)]
    pub theme: Option<String>,
    /// Default UI contrast (`standard` or `more`).
    #[serde(default)]
    pub contrast: Option<String>,
    /// Live dashboard refresh interval in seconds (`0` disables auto-refresh).
    #[serde(default)]
    pub refresh_sec: Option<u64>,
}

/// Optional `[mutation]` manifest section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutationConfig {
    /// Source lines excluded from mutation testing (`[[mutation.exclude]]`).
    #[serde(default)]
    pub exclude: Vec<MutationExclude>,
}

/// One `[[mutation.exclude]]` entry in `pkg.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutationExclude {
    /// Relative source file path.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// Mandatory plain-English reason for exclusion.
    pub reason: String,
}

/// Registry declaration under `[registries]` (either a bare URL/path string or a
/// structured `[registries.<name>]` table with pinned trust roots, mTLS, and scopes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RegistrySpec {
    /// Simple registry URL or local directory path (`local = "../registry"`).
    Url(String),
    /// Structured public/private/air-gapped registry table (`[registries.<name>]`).
    Config(Box<RegistryConfig>),
}

impl RegistrySpec {
    /// Return the primary registry URL or directory path.
    #[must_use]
    pub fn url(&self) -> &str {
        match self {
            Self::Url(u) => u.as_str(),
            Self::Config(c) => c.url.as_str(),
        }
    }

    /// Convert to a normalized `RegistryConfig`.
    #[must_use]
    pub fn to_config(&self) -> RegistryConfig {
        match self {
            Self::Url(u) => RegistryConfig {
                url: u.clone(),
                ..RegistryConfig::default()
            },
            Self::Config(c) => (**c).clone(),
        }
    }
}

/// Structured `[registries.<name>]` table for Public HTTPS, Private HTTPS, and Air-Gapped
/// registries (Tasks 15.7–15.8).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryConfig {
    /// Registry base HTTPS URL or local filesystem path.
    pub url: String,
    /// Optional package scope routed to this registry (e.g. `"@acme"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Pinned Ed25519 trust-root public keys (64-hex or `ed25519:<hex>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trusted_pubkeys: Vec<String>,
    /// Require valid Ed25519 signature verification on every release.
    #[serde(default)]
    pub require_signature: bool,
    /// Enable optional Sigstore/Rekor transparency log verification.
    #[serde(default)]
    pub rekor_verify: bool,
    /// Optional Sigstore/Rekor transparency log URL override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rekor_url: Option<String>,
    /// Environment variable NAME holding a Bearer token (never a raw token!).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_env: Option<String>,
    /// Optional OS keyring service name for Bearer token lookup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyring_service: Option<String>,
    /// Environment variable NAME holding client mTLS certificate path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert_env: Option<String>,
    /// Environment variable NAME holding client mTLS private key path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_key_env: Option<String>,
    /// Environment variable NAME holding custom CA bundle path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_ca_env: Option<String>,
    /// Optional air-gapped offline mirror tarball path (`--offline` hydration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror_tarball: Option<String>,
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
    /// Optional path to an external MCU board definition TOML (e.g. `"boards/esp32c3_devkitm1.toml"`).
    pub board: Option<String>,
    /// Application-required extern symbols, keyed by port in the selected board definition.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub drivers: BTreeMap<String, Vec<String>>,
}

/// `[package]` metadata section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageMeta {
    /// Package name.
    pub name: String,
    /// Strict `SemVer` 2.0.0 version string.
    pub version: String,
    /// Optional source file relative to the package root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// Optional language edition (e.g. `"2026"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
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

/// Language level for scripts and packages without an explicit level.
pub const fn default_level() -> u8 {
    1
}

/// Read the package level even when a local manifest omits publishing metadata.
pub fn package_level(source: &str) -> Option<u8> {
    #[derive(Deserialize)]
    struct Settings {
        level: u8,
    }
    #[derive(Deserialize)]
    struct Document {
        package: Settings,
    }
    let level = toml::from_str::<Document>(source).ok()?.package.level;
    valid_level(level).then_some(level)
}

/// Check the language level used by manifests and command-line overrides.
pub fn valid_level(level: u8) -> bool {
    (1..=3).contains(&level)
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
    /// Optional package memory budget (e.g. `"4MB"`, `"64MB"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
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
            limit: None,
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
            Self::Bits(other) => Err(other.to_string()),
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
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    /// Filesystem level: `"none"`, `"read"`, or `"write"`.
    #[serde(default = "default_fs_none", deserialize_with = "filesystem_level")]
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

fn filesystem_level<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let level = String::deserialize(input)?;
    match level.as_str() {
        "none" | "read" | "write" => Ok(level),
        value => Err(serde::de::Error::unknown_variant(
            value,
            &["none", "read", "write"],
        )),
    }
}

impl Capabilities {
    /// Restrict every operation to the authority shared by both policies.
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        let both = |op| self.permits(op) && other.permits(op);
        let fs = if both("fs:write") {
            "write".to_owned()
        } else if both("fs:read") {
            "read".to_owned()
        } else {
            default_fs_none()
        };
        Self {
            fs,
            net: self.net && other.net,
            exec: self.exec && other.exec,
            env: self.env && other.env,
            ffi: self.ffi && other.ffi,
            gpu: self.gpu && other.gpu,
            stage: self.stage && other.stage,
        }
    }

    /// Resolve a catalog requirement against the operations granted to one package.
    #[must_use]
    pub fn permits(&self, requirement: &str) -> bool {
        match requirement {
            "fs:read" => matches!(self.fs.as_str(), "read" | "write"),
            "fs:write" => self.fs == "write",
            "net" => self.net,
            "exec" => self.exec,
            "env" => self.env,
            "ffi" => self.ffi,
            "gpu" => self.gpu,
            "stage" => self.stage,
            _ => false,
        }
    }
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
    /// Optional renamed package name (`dep = { package = "actual", ... }`).
    pub package: Option<String>,
    /// Inherit dependency specification from `[workspace.dependencies]`.
    #[serde(default)]
    pub workspace: bool,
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
    /// Shared dependencies inherited via `workspace = true`.
    #[serde(default)]
    pub dependencies: BTreeMap<String, DepSpec>,
    /// Non-loosening workspace compliance floor.
    pub compliance: Option<ComplianceOverrides>,
    /// Non-loosening workspace license policy.
    pub licenses: Option<LicensePolicy>,
    /// Workspace-wide audited version freezes.
    #[serde(default)]
    pub freeze: Vec<FreezeRule>,
}
/// Render the starter manifest, quoting the supplied directory name as TOML data.
pub fn starter_manifest(package_name: &str) -> String {
    let license = prpl_constants::PRPL_LICENSE;
    let level = i64::from(default_level());
    toml::toml! {
        [package]
        name = package_name
        version = "0.1.0"
        level = level
        license = license
        owner = "team@example.com"
        description = "Starter PRPL application."
    }
    .to_string()
}

/// Update the parsed package version while preserving comments and unrelated tables.
pub fn update_package_version(mut source: String, current: &str, next: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct VersionField {
        version: toml::Spanned<String>,
    }

    #[derive(Deserialize)]
    struct PackageField {
        package: VersionField,
    }

    let version = toml::from_str::<PackageField>(&source)
        .ok()?
        .package
        .version;
    if version.get_ref() == next {
        return Some(source);
    }
    if version.get_ref() != current {
        return None;
    }
    source.replace_range(
        version.span(),
        &toml::Value::String(next.to_owned()).to_string(),
    );
    Some(source)
}
