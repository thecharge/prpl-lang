//! Unified Public HTTPS, Private HTTPS, and Air-Gapped Mirror Registry protocol
//! (Tasks 15.7–15.8).

use crate::fetch::FetchOptions;
use crate::manifest::{AuthEnvConfig, RegistryConfig, RegistrySpec};
use prpl_stdlib::pure_modules::crypto_ext::ed25519_verify;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Abstraction allowing `fetch_dependency*` to accept both legacy `BTreeMap<String, String>`
/// and structured `BTreeMap<String, RegistrySpec>`.
pub trait RegistryEntryRef {
    /// Normalize this entry into a [`RegistryConfig`].
    fn as_registry_config(&self) -> Cow<'_, RegistryConfig>;
}

impl RegistryEntryRef for String {
    fn as_registry_config(&self) -> Cow<'_, RegistryConfig> {
        Cow::Owned(RegistryConfig {
            url: self.clone(),
            ..RegistryConfig::default()
        })
    }
}

impl RegistryEntryRef for RegistrySpec {
    fn as_registry_config(&self) -> Cow<'_, RegistryConfig> {
        match self {
            Self::Url(u) => Cow::Owned(RegistryConfig {
                url: u.clone(),
                ..RegistryConfig::default()
            }),
            Self::Config(c) => Cow::Borrowed(c.as_ref()),
        }
    }
}

/// One release entry in a sparse HTTPS registry index (`index/<prefix>/<name>.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparseIndexEntry {
    /// Package name (bare or `@org/pkg`).
    pub name: String,
    /// Exact `SemVer` 2.0.0 version string.
    pub version: String,
    /// Expected SHA-256 hex digest of `artifact.tar.gz`.
    pub archive_sha256: String,
    /// Expected SHA-256 hex digest of the unpacked tree.
    #[serde(default)]
    pub tree_sha256: Option<String>,
    /// True if this release has been yanked.
    #[serde(default)]
    pub yanked: bool,
    /// Optional explicit artifact download URL override.
    #[serde(default)]
    pub download_url: Option<String>,
    /// Optional explicit signature.json URL override.
    #[serde(default)]
    pub signature_url: Option<String>,
}

/// Optional Sigstore/Rekor transparency log verification bundle (`rekor_bundle.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RekorBundle {
    /// Rekor transparency log identifier (64-hex SHA-256 of log public key).
    pub log_id: String,
    /// Monotonic log entry index.
    pub log_index: u64,
    /// Unix timestamp when the entry was integrated.
    pub integrated_time: u64,
    /// SHA-256 hex digest of the release `artifact.tar.gz`.
    pub artifact_sha256: String,
    /// SHA-256 hex digest of the canonical `prpl-release-v2` payload.
    pub payload_sha256: String,
    /// Inclusion proof Merkle root hash (64-hex).
    pub root_hash: String,
    /// Merkle inclusion proof leaf hash (64-hex; `sha256(0x00 || artifact_sha256 || ":" || payload_sha256)`).
    pub leaf_hash: String,
    /// Sibling hashes along the Merkle path (`"L:<hex>"` or `"R:<hex>"`).
    #[serde(default)]
    pub hashes: Vec<String>,
    /// Hex-encoded 32-byte Ed25519 public key of the pinned Rekor transparency log (64-hex).
    #[serde(default)]
    pub rekor_public_key: String,
    /// Hex-encoded 64-byte Ed25519 Signed Entry Timestamp (SET) / checkpoint signature (128-hex).
    #[serde(default)]
    pub signed_entry_timestamp: String,
}

/// Compute the deterministic sparse index relative path for `pkg_name`.
///
/// Follows Cargo-style sparse sharding for bare names (`1/a`, `2/ab`, `3/a/abc`, `ab/cd/abcd`)
/// and `<org>/<pkg>` for scoped `@org/pkg` names.
#[must_use]
pub fn sparse_index_path(pkg_name: &str) -> String {
    if let Some((scope, short)) = pkg_name.split_once('/') {
        let org = scope.trim_start_matches('@');
        return format!("index/{org}/{short}.json");
    }
    let lower = pkg_name.to_ascii_lowercase();
    match lower.len() {
        0 | 1 => format!("index/1/{lower}.json"),
        2 => format!("index/2/{lower}.json"),
        3 => format!("index/3/{}/{lower}.json", &lower[..1]),
        _ => format!("index/{}/{}/{lower}.json", &lower[..2], &lower[2..4]),
    }
}

/// Parse a sparse index document (JSON array, `{ "versions": [...] }`, or NDJSON lines).
pub fn parse_sparse_index(bytes: &[u8]) -> Result<Vec<SparseIndexEntry>, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|e| format!(prpl_diag::error_text!(sparse_index_utf8), e))?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('[') {
        return serde_json::from_str(trimmed)
            .map_err(|e| format!(prpl_diag::error_text!(sparse_index_json), e));
    }
    if trimmed.starts_with('{')
        && !trimmed.contains('\n')
        && let Ok(single) = serde_json::from_str::<SparseIndexEntry>(trimmed)
    {
        return Ok(vec![single]);
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
        && let Some(arr) = val.get("versions")
    {
        return serde_json::from_value(arr.clone())
            .map_err(|e| format!(prpl_diag::error_text!(sparse_index_versions), e));
    }
    let mut entries = Vec::new();
    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        let entry: SparseIndexEntry = serde_json::from_str(l)
            .map_err(|e| format!(prpl_diag::error_text!(sparse_index_ndjson), e))?;
        entries.push(entry);
    }
    Ok(entries)
}

/// Select the highest non-yanked sparse index entry matching `ver_req`.
#[must_use]
pub fn select_sparse_entry<'a>(
    entries: &'a [SparseIndexEntry],
    ver_req: &str,
) -> Option<&'a SparseIndexEntry> {
    if let Ok(exact) = Version::parse(ver_req) {
        return entries
            .iter()
            .find(|e| !e.yanked && Version::parse(&e.version).ok().as_ref() == Some(&exact));
    }
    let req = VersionReq::parse(ver_req).ok()?;
    entries
        .iter()
        .filter(|e| !e.yanked)
        .filter_map(|e| {
            let v = Version::parse(&e.version).ok()?;
            req.matches(&v).then_some((v, e))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, e)| e)
}

/// Fetch and resolve a package version from a sparse HTTPS registry index.
pub fn resolve_sparse_index_version(
    reg_url: &str,
    reg_name: &str,
    pkg_name: &str,
    ver_req: &str,
    opts: &FetchOptions,
) -> crate::PkgResult<Option<SparseIndexEntry>> {
    let rel = sparse_index_path(pkg_name);
    let url = format!("{}/{rel}", reg_url.trim_end_matches('/'));
    let tmp = tempfile::tempdir()
        .map_err(|_| Box::new(prpl_diag::dependencies::cache_directory("pkg.toml", 1)))?;
    let dest = tmp.path().join("index.json");
    let fetched = super::registry::fetch_optional_https_file(&url, reg_name, &dest, opts)?;
    if !fetched {
        return Ok(None);
    }
    let bytes = fs::read(&dest)
        .map_err(|_| Box::new(prpl_diag::dependencies::cache_directory("pkg.toml", 1)))?;
    let entries = parse_sparse_index(&bytes).map_err(|msg| {
        Box::new(prpl_diag::dependencies::private_fetch(
            "pkg.toml", 1, pkg_name, ver_req, &msg,
        ))
    })?;
    Ok(select_sparse_entry(&entries, ver_req).cloned())
}

/// Compute the canonical Rekor transparency leaf hash for `(artifact_sha256, payload_sha256)`.
#[must_use]
pub fn rekor_leaf_hash(artifact_sha256: &str, payload_sha256: &str) -> String {
    let mut h = Sha256::new();
    h.update([0x00u8]);
    h.update(artifact_sha256.to_ascii_lowercase().as_bytes());
    h.update(b":");
    h.update(payload_sha256.to_ascii_lowercase().as_bytes());
    super::hex_lower(&h.finalize())
}

/// Build the canonical Rekor Signed Entry Timestamp (SET) / checkpoint payload.
#[must_use]
pub fn canonical_rekor_set_payload(
    log_id: &str,
    log_index: u64,
    integrated_time: u64,
    root_hash: &str,
    leaf_hash: &str,
) -> String {
    format!(
        "prpl-rekor-set-v1\nlog_id={}\nlog_index={log_index}\nintegrated_time={integrated_time}\nroot_hash={}\nleaf_hash={}\n",
        log_id.to_ascii_lowercase(),
        root_hash.to_ascii_lowercase(),
        leaf_hash.to_ascii_lowercase(),
    )
}

/// Verify a Sigstore/Rekor transparency log bundle fail-closed (`E033`).
///
/// Requires a valid Ed25519 Signed Entry Timestamp (SET) / checkpoint signature over the
/// canonical inclusion payload (`log_id`, `log_index`, `integrated_time`, `root_hash`,
/// `leaf_hash`) signed by a key in `pinned_rekor_pubkeys`.
pub fn verify_rekor_bundle(
    name: &str,
    ver: &str,
    bundle_bytes: &[u8],
    expected_artifact_sha: &str,
    expected_payload_sha: &str,
    pinned_rekor_pubkeys: &[String],
) -> crate::PkgResult<RekorBundle> {
    if expected_artifact_sha.is_empty() || expected_payload_sha.is_empty() {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "missing expected release digests for Rekor verification",
            "Rekor verification requires non-empty verified artifact and payload digests.",
        ));
    }
    let bundle: RekorBundle = serde_json::from_slice(bundle_bytes).map_err(|_| {
        super::signature::sig_error_public(
            name,
            ver,
            "invalid rekor_bundle.json syntax",
            "Rekor transparency bundle could not be parsed.",
        )
    })?;
    if !is_hex_64(&bundle.log_id) {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "invalid Rekor log_id",
            "Rekor log_id must be a 64-character hex digest.",
        ));
    }
    if !bundle
        .artifact_sha256
        .eq_ignore_ascii_case(expected_artifact_sha)
        || !bundle
            .payload_sha256
            .eq_ignore_ascii_case(expected_payload_sha)
    {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "Rekor transparency digest mismatch",
            "Rekor bundle digests do not match the signed release artifact.",
        ));
    }
    let expected_leaf = rekor_leaf_hash(expected_artifact_sha, expected_payload_sha);
    if bundle.leaf_hash.to_ascii_lowercase() != expected_leaf {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "Rekor leaf hash mismatch",
            "Rekor inclusion proof leaf hash does not match artifact and payload.",
        ));
    }
    verify_merkle_inclusion(name, ver, &bundle)?;
    verify_rekor_set_signature(name, ver, &bundle, pinned_rekor_pubkeys)?;
    Ok(bundle)
}

fn verify_rekor_set_signature(
    name: &str,
    ver: &str,
    bundle: &RekorBundle,
    pinned_rekor_pubkeys: &[String],
) -> crate::PkgResult<()> {
    let allowed: BTreeSet<String> = pinned_rekor_pubkeys
        .iter()
        .map(|k| normalize_pubkey_hex(k))
        .filter(|k| !k.is_empty())
        .collect();
    if allowed.is_empty() {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "missing pinned Rekor public keys",
            "Rekor transparency verification requires at least one pinned Rekor Ed25519 public key.",
        ));
    }
    let pk_norm = normalize_pubkey_hex(&bundle.rekor_public_key);
    let Some(pk_bytes) = decode_hex_fixed::<32>(&pk_norm) else {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "missing or invalid Rekor public key",
            "Rekor bundle must provide a 64-character hex Ed25519 rekor_public_key.",
        ));
    };
    if !allowed.contains(&pk_norm) {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "unpinned Rekor transparency log key",
            "Rekor bundle public key is not in the pinned trust-root key set.",
        ));
    }
    let expected_log_id = super::hex_lower(&Sha256::digest(pk_bytes));
    if !bundle.log_id.eq_ignore_ascii_case(&expected_log_id) {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "Rekor log_id does not match pinned public key",
            "Rekor log_id must equal SHA-256 of the pinned Rekor public key.",
        ));
    }
    let Some(sig_bytes) = decode_hex_fixed::<64>(bundle.signed_entry_timestamp.trim()) else {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "missing or invalid Rekor signed_entry_timestamp",
            "Rekor bundle must include a 128-character hex Ed25519 signed_entry_timestamp.",
        ));
    };
    let set_payload = canonical_rekor_set_payload(
        &bundle.log_id,
        bundle.log_index,
        bundle.integrated_time,
        &bundle.root_hash,
        &bundle.leaf_hash,
    );
    if !ed25519_verify(&pk_bytes, set_payload.as_bytes(), &sig_bytes) {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "invalid Rekor signed_entry_timestamp signature",
            "Ed25519 verification of the Rekor SET/checkpoint signature failed.",
        ));
    }
    Ok(())
}

fn normalize_pubkey_hex(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("ed25519:")
        .or_else(|| trimmed.strip_prefix("ED25519:"))
        .unwrap_or(trimmed);
    stripped.trim().to_ascii_lowercase()
}

fn is_hex_64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn decode_hex_fixed<const N: usize>(hex: &str) -> Option<[u8; N]> {
    if hex.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (slot, chunk) in out.iter_mut().zip(hex.as_bytes().chunks_exact(2)) {
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn verify_merkle_inclusion(name: &str, ver: &str, bundle: &RekorBundle) -> crate::PkgResult<()> {
    let mut current = bundle.leaf_hash.to_ascii_lowercase();
    for step in &bundle.hashes {
        let Some((side, sibling)) = step.split_once(':') else {
            return Err(super::signature::sig_error_public(
                name,
                ver,
                "malformed Rekor inclusion proof step",
                "Each Rekor proof hash must use L:<hex> or R:<hex> format.",
            ));
        };
        if !matches!(side, "L" | "R") || !is_hex_64(sibling) {
            return Err(super::signature::sig_error_public(
                name,
                ver,
                "malformed Rekor inclusion proof step",
                "Each Rekor proof hash must use L:<64-hex> or R:<64-hex> format.",
            ));
        }
        let mut h = Sha256::new();
        h.update([0x01u8]);
        if side == "L" {
            h.update(sibling.to_ascii_lowercase().as_bytes());
            h.update(current.as_bytes());
        } else {
            h.update(current.as_bytes());
            h.update(sibling.to_ascii_lowercase().as_bytes());
        }
        current = super::hex_lower(&h.finalize());
    }
    if current != bundle.root_hash.to_ascii_lowercase() {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "Rekor Merkle root mismatch",
            "Rekor inclusion proof does not reconstruct the signed root_hash.",
        ));
    }
    Ok(())
}

/// Resolve the target `(registry_name, RegistryConfig)` for `dep_name`, supporting
/// explicit `spec.registry`, scoped `@org/pkg` auto-routing, and `"default"`.
pub fn resolve_registry_for_dep<R: RegistryEntryRef>(
    dep_name: &str,
    explicit_registry: Option<&str>,
    registries: &BTreeMap<String, R>,
) -> crate::PkgResult<(String, RegistryConfig)> {
    if let Some(reg_name) = explicit_registry {
        let entry = registries.get(reg_name).ok_or_else(|| {
            Box::new(prpl_diag::dependencies::unknown_registry(
                "pkg.toml", 1, reg_name, dep_name,
            ))
        })?;
        return Ok((reg_name.to_owned(), entry.as_registry_config().into_owned()));
    }
    if let Some((scope, _)) = dep_name.split_once('/')
        && scope.starts_with('@')
    {
        for (reg_name, entry) in registries {
            let cfg = entry.as_registry_config();
            if cfg.scope.as_deref() == Some(scope) {
                return Ok((reg_name.clone(), cfg.into_owned()));
            }
        }
    }
    let entry = registries.get("default").ok_or_else(|| {
        Box::new(prpl_diag::dependencies::unknown_registry(
            "pkg.toml", 1, "default", dep_name,
        ))
    })?;
    Ok((
        "default".to_owned(),
        entry.as_registry_config().into_owned(),
    ))
}

/// Resolve a Bearer token from a local/OS keyring file when `keyring_service` is configured.
#[must_use]
pub fn resolve_keyring_token(service: &str) -> Option<String> {
    if service.is_empty()
        || service.contains('/')
        || service.contains('\\')
        || service.contains("..")
    {
        return None;
    }
    let base = std::env::var(prpl_constants::env::KEYRING_DIR)
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var(prpl_constants::env::HOME).ok().map(|h| {
                PathBuf::from(h)
                    .join(".config")
                    .join("prpl")
                    .join("keyring")
            })
        })?;
    let token_path = base.join(format!("{service}.token"));
    let raw = fs::read_to_string(token_path).ok()?;
    let trimmed = raw.trim().to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

/// Merge `[registries.<name>]` auth/mTLS fields into a cloned [`FetchOptions`].
#[must_use]
pub fn merge_registry_fetch_options(
    reg_name: &str,
    reg_cfg: &RegistryConfig,
    opts: &FetchOptions,
) -> FetchOptions {
    let mut merged = opts.clone();
    let existing = merged.auth.get(reg_name).cloned().unwrap_or_default();
    let combined = AuthEnvConfig {
        token_env: reg_cfg.token_env.clone().or(existing.token_env),
        ssh_key_env: existing.ssh_key_env,
        tls_cert_env: reg_cfg.tls_cert_env.clone().or(existing.tls_cert_env),
        tls_key_env: reg_cfg.tls_key_env.clone().or(existing.tls_key_env),
        tls_ca_env: reg_cfg.tls_ca_env.clone().or(existing.tls_ca_env),
    };
    merged.auth.insert(reg_name.to_owned(), combined);
    merged
}

/// Hydrate a package release from an offline air-gapped mirror tarball (`--offline`).
///
/// The mirror tarball must contain `<name>/<ver>/artifact.tar.gz` (and optional `signature.json`).
pub fn hydrate_from_mirror_tarball(
    name: &str,
    ver: &str,
    mirror_tarball: &Path,
    reg_cfg: &RegistryConfig,
    cache_dir: &Path,
) -> crate::PkgResult<super::FetchedDep> {
    if !mirror_tarball.is_file() {
        return Err(Box::new(prpl_diag::dependencies::offline_registry(
            "pkg.toml", 1, name, ver,
        )));
    }
    let tmp = tempfile::tempdir()
        .map_err(|_| Box::new(prpl_diag::dependencies::cache_directory("pkg.toml", 1)))?;
    super::extract_registry_tarball(name, ver, mirror_tarball, tmp.path())?;
    let rel_dir = tmp.path().join(name).join(ver);
    let archive_path = rel_dir.join("artifact.tar.gz");
    if !archive_path.is_file() {
        return Err(Box::new(prpl_diag::dependencies::offline_registry(
            "pkg.toml", 1, name, ver,
        )));
    }
    let sig_path = rel_dir.join("signature.json");
    let verified = super::signature::verify_downloaded_https_release_with_policy(
        name,
        ver,
        &archive_path,
        sig_path.is_file().then_some(sig_path.as_path()),
        &reg_cfg.trusted_pubkeys,
        reg_cfg.require_signature,
    )?;
    let safe_key = super::short_hash(&format!("mirror:{}:{name}:{ver}", mirror_tarball.display()));
    let safe_name = name.replace('/', "_");
    let staged_dir = cache_dir.join(format!("reg_{safe_name}_{ver}_{safe_key}"));
    super::registry::stage(&staged_dir, |dir| {
        super::extract_registry_tarball(name, ver, &archive_path, dir)
    })?;
    let tree_sha256 = if let Some(v) = &verified {
        super::signature::verify_extracted_tree(name, ver, &staged_dir, &v.tree_sha256)?
    } else {
        super::hash_tree_sha256(&staged_dir)?
    };
    let artifact_sha256 = verified.as_ref().map_or_else(
        || super::compute_registry_artifact_hash(&rel_dir, &tree_sha256),
        |v| v.archive_sha256.clone(),
    );
    Ok(super::FetchedDep {
        root_dir: staged_dir,
        source: super::FetchedSource::Registry {
            registry: super::sanitize_url_for_storage(&reg_cfg.url),
            version: ver.to_owned(),
        },
        tree_sha256,
        artifact_sha256,
    })
}

/// Fetch and verify `rekor_bundle.json` alongside a downloaded HTTPS registry release.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fetch_and_verify_rekor_bundle(
    name: &str,
    ver: &str,
    reg_name: &str,
    reg_url: &str,
    pkg_dir: &Path,
    sig_path: &Path,
    verified: Option<&super::VerifiedRelease>,
    pinned_pubkeys: &[String],
    opts: &FetchOptions,
) -> crate::PkgResult<()> {
    let Some(verified_release) = verified else {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "missing verified release signature for Rekor check",
            "Rekor transparency verification requires a verified signature.json.",
        ));
    };
    let expected_art = verified_release.archive_sha256.as_str();
    if expected_art.is_empty() {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "missing verified archive_sha256 for Rekor check",
            "Verified release metadata did not contain a non-empty archive_sha256.",
        ));
    }
    let rekor_url = format!(
        "{}/{name}/{ver}/rekor_bundle.json",
        reg_url.trim_end_matches('/')
    );
    let rekor_path = pkg_dir.join("rekor_bundle.json");
    let rekor_ok =
        super::registry::fetch_optional_https_file(&rekor_url, reg_name, &rekor_path, opts)?;
    if !rekor_ok {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "missing required rekor_bundle.json",
            "Rekor transparency verification is enabled, but rekor_bundle.json was not found.",
        ));
    }
    let rekor_bytes = fs::read(&rekor_path).map_err(|_| {
        Box::new(prpl_diag::dependencies::archive_extraction(
            "pkg.toml", 1, name, ver,
        ))
    })?;
    let sig_bytes = fs::read(sig_path).map_err(|_| {
        super::signature::sig_error_public(
            name,
            ver,
            "missing signature.json for Rekor check",
            "Rekor transparency verification requires a readable signature.json.",
        )
    })?;
    let sig_val: serde_json::Value = serde_json::from_slice(&sig_bytes).map_err(|_| {
        super::signature::sig_error_public(
            name,
            ver,
            "invalid signature.json for Rekor check",
            "Could not parse signature.json while verifying Rekor transparency bundle.",
        )
    })?;
    let Some(expected_payload) = sig_val
        .get("payload_sha256")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Err(super::signature::sig_error_public(
            name,
            ver,
            "missing payload_sha256 in signature.json",
            "Rekor transparency verification requires a non-empty payload_sha256 in signature.json.",
        ));
    };
    let mut merged_keys = pinned_pubkeys.to_vec();
    if let Some(env_keys) = super::signature::env_trusted_pubkeys() {
        merged_keys.extend(env_keys);
    }
    verify_rekor_bundle(
        name,
        ver,
        &rekor_bytes,
        expected_art,
        expected_payload,
        &merged_keys,
    )?;
    let _ = fs::remove_file(&rekor_path);
    Ok(())
}

/// Verify signature + optional Rekor bundle and extract a downloaded HTTPS release tarball.
#[allow(clippy::too_many_arguments)]
pub(crate) fn verify_and_extract_https_release(
    name: &str,
    ver: &str,
    reg_name: &str,
    reg_url: &str,
    reg_cfg: &RegistryConfig,
    archive_path: &Path,
    pkg_dir: &Path,
    opts: &FetchOptions,
) -> crate::PkgResult<()> {
    let sig_url = format!(
        "{}/{name}/{ver}/signature.json",
        reg_url.trim_end_matches('/')
    );
    let sig_path = pkg_dir.join("signature.json");
    let sig_ok = super::registry::fetch_optional_https_file(&sig_url, reg_name, &sig_path, opts)?;
    let verified = super::signature::verify_downloaded_https_release_with_policy(
        name,
        ver,
        archive_path,
        sig_ok.then_some(sig_path.as_path()),
        &reg_cfg.trusted_pubkeys,
        reg_cfg.require_signature,
    )?;
    if reg_cfg.rekor_verify {
        fetch_and_verify_rekor_bundle(
            name,
            ver,
            reg_name,
            reg_url,
            pkg_dir,
            &sig_path,
            verified.as_ref(),
            &reg_cfg.trusted_pubkeys,
            opts,
        )?;
    }
    super::extract_registry_tarball(name, ver, archive_path, pkg_dir)?;
    if let Some(v) = verified {
        let _ = fs::remove_file(archive_path);
        let _ = fs::remove_file(&sig_path);
        super::signature::verify_extracted_tree(name, ver, pkg_dir, &v.tree_sha256)?;
    }
    Ok(())
}
