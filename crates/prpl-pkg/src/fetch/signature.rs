//! Cryptographic release signature (`signature.json`) and `archive_sha256` verification
//! (`Security A`, Task 15.1).

use prpl_diag::Diagnostic;
use prpl_stdlib::crypto::{constant_time_eq, from_hex, hmac_sha256_bytes};
use prpl_stdlib::pure_modules::crypto_ext::ed25519_verify;
use prpl_stdlib::pure_modules::pqc_lattice::{
    MLDSA87_PK_LEN, MLDSA87_SIG_LEN, lms_sha256_192_verify, mldsa87_verify_ctx,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::Path;

/// Verified metadata extracted from a release's `signature.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedRelease {
    /// Verified `archive_sha256` hex digest matching `artifact.tar.gz`.
    pub archive_sha256: String,
    /// Verified `tree_sha256` hex digest of the unpacked package tree.
    pub tree_sha256: String,
    /// Recorded cryptographic provenance URI / descriptor for `prpl.lock`.
    pub provenance: String,
}

#[derive(Debug, serde::Deserialize)]
struct ReleaseSignatureDoc {
    name: String,
    version: String,
    archive_sha256: String,
    tree_sha256: String,
    api_sha256: String,
    sbom_sha256: String,
    payload_sha256: String,
    algorithm: String,
    signature: String,
    #[serde(default)]
    public_key: Option<String>,
    #[serde(default)]
    signed_by: Option<String>,
    #[serde(default)]
    format_version: Option<String>,
    #[serde(default)]
    pqc_algorithm: Option<String>,
    #[serde(default)]
    pqc_public_key: Option<String>,
    #[serde(default)]
    pqc_signature: Option<String>,
}

/// Read pinned Ed25519 trust-root public keys from `PRPL_TRUSTED_PUBKEYS` (comma-separated).
pub(crate) fn env_trusted_pubkeys() -> Option<Vec<String>> {
    let raw = std::env::var(prpl_constants::env::TRUSTED_PUBKEYS).ok()?;
    let keys: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    (!keys.is_empty()).then_some(keys)
}

/// Return `true` when `PRPL_REQUIRE_SIGNATURE` is set to a truthy value (`1`, `true`, `yes`).
pub(crate) fn env_requires_signature() -> bool {
    std::env::var(prpl_constants::env::REQUIRE_SIGNATURE)
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

/// Read optional HMAC-SHA256 release verification key from `PRPL_SIGNING_KEY`.
fn env_hmac_key() -> Option<Vec<u8>> {
    let raw = std::env::var(prpl_constants::env::SIGNING_KEY).ok()?;
    (!raw.is_empty()).then_some(raw.into_bytes())
}

/// Build the canonical `prpl-release-v2` signing payload.
#[must_use]
pub fn canonical_release_payload(
    name: &str,
    version: &str,
    archive_sha256: &str,
    tree_sha256: &str,
    api_sha256: &str,
    sbom_sha256: &str,
) -> String {
    format!(
        "prpl-release-v2\narchive_sha256={archive_sha256}\nname={name}\nversion={version}\ntree_sha256={tree_sha256}\napi_sha256={api_sha256}\nsbom_sha256={sbom_sha256}\n"
    )
}

/// Build the canonical `prpl-release-v3` post-quantum dual-signing payload.
#[must_use]
pub fn canonical_release_payload_v3(
    name: &str,
    version: &str,
    archive_sha256: &str,
    tree_sha256: &str,
    api_sha256: &str,
    sbom_sha256: &str,
) -> String {
    format!(
        "prpl-release-v3\narchive_sha256={archive_sha256}\nname={name}\nversion={version}\ntree_sha256={tree_sha256}\napi_sha256={api_sha256}\nsbom_sha256={sbom_sha256}\n"
    )
}

/// FIPS 204 context domain separator for `prpl-release-v3` ML-DSA-87 signatures.
pub const RELEASE_V3_PQC_CTX: &[u8] = b"prpl-release-v3";

/// Verify `signature.json` and `artifact.tar.gz` bytes fail-closed (`E033`).
///
/// Enforces:
/// - `name` and `version` match the requested package;
/// - `archive_sha256` equals SHA-256 of `archive_bytes`;
/// - `payload_sha256` equals SHA-256 of the canonical `prpl-release-v2` payload;
/// - Ed25519 signature verifies over `prpl-release-v2` (and matches `trusted_pubkeys` when pinned);
/// - unsigned (`sha256-digest`) releases are rejected when `require_ed25519` or `trusted_pubkeys` is set.
pub fn verify_release_signature(
    name: &str,
    ver: &str,
    archive_bytes: &[u8],
    sig_json_bytes: &[u8],
    trusted_pubkeys: Option<&[String]>,
    require_ed25519: bool,
) -> crate::PkgResult<VerifiedRelease> {
    let hmac_key = env_hmac_key();
    verify_release_signature_with_hmac_key(
        name,
        ver,
        archive_bytes,
        sig_json_bytes,
        trusted_pubkeys,
        require_ed25519,
        hmac_key.as_deref(),
    )
}

/// Verify `signature.json` and `artifact.tar.gz` bytes fail-closed (`E033`) with an explicit
/// optional HMAC-SHA256 shared verification secret.
pub fn verify_release_signature_with_hmac_key(
    name: &str,
    ver: &str,
    archive_bytes: &[u8],
    sig_json_bytes: &[u8],
    trusted_pubkeys: Option<&[String]>,
    require_ed25519: bool,
    hmac_key: Option<&[u8]>,
) -> crate::PkgResult<VerifiedRelease> {
    let doc: ReleaseSignatureDoc = serde_json::from_slice(sig_json_bytes).map_err(|_| {
        sig_error(
            name,
            ver,
            "invalid signature.json syntax",
            "Release signature metadata could not be parsed.",
        )
    })?;
    if doc.name != name || doc.version != ver {
        return Err(sig_error(
            name,
            ver,
            "signature.json package identity mismatch",
            "Signed metadata does not match the requested package name and version.",
        ));
    }
    let actual_archive_sha = sha256_hex(archive_bytes);
    if actual_archive_sha != doc.archive_sha256.to_ascii_lowercase() {
        return Err(sig_error(
            name,
            ver,
            "archive_sha256 mismatch against signature.json",
            "The downloaded artifact.tar.gz differs from the signed archive digest.",
        ));
    }
    let is_v3 = doc.format_version.as_deref() == Some("prpl-release-v3")
        || matches!(
            doc.algorithm.as_str(),
            "ed25519+mldsa87" | "mldsa87" | "lms-sha256-192"
        );
    let payload = if is_v3 {
        canonical_release_payload_v3(
            &doc.name,
            &doc.version,
            &doc.archive_sha256,
            &doc.tree_sha256,
            &doc.api_sha256,
            &doc.sbom_sha256,
        )
    } else {
        canonical_release_payload(
            &doc.name,
            &doc.version,
            &doc.archive_sha256,
            &doc.tree_sha256,
            &doc.api_sha256,
            &doc.sbom_sha256,
        )
    };
    let expected_payload_sha = sha256_hex(payload.as_bytes());
    if expected_payload_sha != doc.payload_sha256.to_ascii_lowercase() {
        return Err(sig_error(
            name,
            ver,
            "payload_sha256 mismatch in signature.json",
            "Signed release payload digest does not match the metadata fields.",
        ));
    }

    verify_algorithm(
        &doc,
        name,
        ver,
        payload.as_bytes(),
        &expected_payload_sha,
        trusted_pubkeys,
        require_ed25519,
        hmac_key,
    )?;

    let signer = doc.signed_by.as_deref().unwrap_or("registry-publisher");
    let prefix = if is_v3 {
        "prpl-release-v3"
    } else {
        "prpl-release-v2"
    };
    let provenance = format!("{prefix}:{}:{signer}", doc.algorithm);
    Ok(VerifiedRelease {
        archive_sha256: actual_archive_sha,
        tree_sha256: doc.tree_sha256.to_ascii_lowercase(),
        provenance,
    })
}

#[allow(clippy::too_many_arguments)]
fn verify_algorithm(
    doc: &ReleaseSignatureDoc,
    name: &str,
    ver: &str,
    payload: &[u8],
    expected_payload_sha: &str,
    trusted_pubkeys: Option<&[String]>,
    require_ed25519: bool,
    hmac_key: Option<&[u8]>,
) -> crate::PkgResult<()> {
    let must_be_ed25519 = require_ed25519 || trusted_pubkeys.is_some();
    match doc.algorithm.as_str() {
        "ed25519" => verify_ed25519_doc(doc, name, ver, payload, trusted_pubkeys),
        "ed25519+mldsa87" => {
            if let Some(alg) = doc.pqc_algorithm.as_deref()
                && !matches!(alg, "ml-dsa-87" | "mldsa87")
            {
                return Err(sig_error(
                    name,
                    ver,
                    "unsupported PQC algorithm in dual signature",
                    "Dual signatures require ml-dsa-87 as the post-quantum algorithm.",
                ));
            }
            verify_ed25519_doc(doc, name, ver, payload, trusted_pubkeys)?;
            // Pin ML-DSA-87 whenever any PQC (non-32-byte-Ed25519) key is configured in
            // `trusted_pubkeys`, preventing substitution of an unpinned ML-DSA-87 keypair.
            let pqc_trusted = has_pqc_trusted_keys(trusted_pubkeys)
                .then_some(trusted_pubkeys)
                .flatten();
            verify_mldsa87_fields(
                doc.pqc_public_key.as_deref(),
                doc.pqc_signature.as_deref(),
                name,
                ver,
                payload,
                pqc_trusted,
            )
        }
        "mldsa87" => {
            if require_ed25519 && trusted_pubkeys.is_none() {
                return Err(sig_error(
                    name,
                    ver,
                    "unpinned ML-DSA-87 release signature rejected",
                    "Pure ML-DSA-87 requires a pinned trust-root key when signature policy is enforced.",
                ));
            }
            verify_mldsa87_fields(
                doc.pqc_public_key.as_deref().or(doc.public_key.as_deref()),
                doc.pqc_signature
                    .as_deref()
                    .or(Some(doc.signature.as_str())),
                name,
                ver,
                payload,
                trusted_pubkeys,
            )
        }
        "lms-sha256-192" => {
            if require_ed25519 && trusted_pubkeys.is_none() {
                return Err(sig_error(
                    name,
                    ver,
                    "unpinned LMS-SHA256/192 release signature rejected",
                    "LMS-SHA256/192 requires a pinned trust-root key when signature policy is enforced.",
                ));
            }
            verify_lms_doc(doc, name, ver, payload, trusted_pubkeys)
        }
        "sha256-digest" => {
            verify_sha256_digest_doc(doc, name, ver, expected_payload_sha, must_be_ed25519)
        }
        "hmac-sha256" => verify_hmac_sha256_doc(doc, name, ver, payload, must_be_ed25519, hmac_key),
        _ => Err(sig_error(
            name,
            ver,
            "unsupported signature algorithm",
            "Release signature.json uses an unrecognized algorithm.",
        )),
    }
}

fn verify_sha256_digest_doc(
    doc: &ReleaseSignatureDoc,
    name: &str,
    ver: &str,
    expected_payload_sha: &str,
    must_be_ed25519: bool,
) -> crate::PkgResult<()> {
    if must_be_ed25519 {
        return Err(sig_error(
            name,
            ver,
            "unsigned sha256-digest release rejected",
            "A valid pinned cryptographic signature is required for this package.",
        ));
    }
    let got = doc.signature.trim().to_ascii_lowercase();
    if !constant_time_eq(got.as_bytes(), expected_payload_sha.as_bytes()) {
        return Err(sig_error(
            name,
            ver,
            "sha256-digest signature mismatch",
            "Release signature digest does not match the canonical payload.",
        ));
    }
    Ok(())
}

fn verify_hmac_sha256_doc(
    doc: &ReleaseSignatureDoc,
    name: &str,
    ver: &str,
    payload: &[u8],
    must_be_ed25519: bool,
    hmac_key: Option<&[u8]>,
) -> crate::PkgResult<()> {
    if must_be_ed25519 {
        return Err(sig_error(
            name,
            ver,
            "non-Ed25519 release signature rejected",
            "A valid pinned cryptographic signature is required for this package.",
        ));
    }
    let Some(key) = hmac_key.filter(|k| !k.is_empty()) else {
        return Err(sig_error(
            name,
            ver,
            "missing HMAC-SHA256 verification key",
            "Release hmac-sha256 signature cannot be verified without a configured shared secret.",
        ));
    };
    let Some(provided) = decode_hex_fixed::<32>(doc.signature.trim()) else {
        return Err(sig_error(
            name,
            ver,
            "malformed hmac-sha256 signature",
            "Release HMAC signature must be 64 hex characters.",
        ));
    };
    let expected = hmac_sha256_bytes(key, payload);
    if !constant_time_eq(&provided, &expected) {
        return Err(sig_error(
            name,
            ver,
            "invalid hmac-sha256 release signature",
            "Cryptographic HMAC-SHA256 verification failed for artifact.tar.gz.",
        ));
    }
    Ok(())
}

fn has_pqc_trusted_keys(trusted_pubkeys: Option<&[String]>) -> bool {
    trusted_pubkeys.is_some_and(|keys| {
        keys.iter()
            .any(|k| decode_hex_fixed::<32>(k.trim()).is_none())
    })
}

fn enforce_pinned_pubkey(
    pk_hex: &str,
    trusted_pubkeys: Option<&[String]>,
    name: &str,
    ver: &str,
    alg_label: &str,
) -> crate::PkgResult<String> {
    let pk_norm = pk_hex.trim().to_ascii_lowercase();
    if let Some(trusted) = trusted_pubkeys {
        let allowed: BTreeSet<String> = trusted
            .iter()
            .map(|k| k.trim().to_ascii_lowercase())
            .collect();
        if !allowed.contains(&pk_norm) {
            return Err(sig_error(
                name,
                ver,
                &format!("untrusted {alg_label} signing key"),
                "Release public key is not in the pinned trust-root key set.",
            ));
        }
    }
    Ok(pk_norm)
}

fn verify_ed25519_doc(
    doc: &ReleaseSignatureDoc,
    name: &str,
    ver: &str,
    payload: &[u8],
    trusted_pubkeys: Option<&[String]>,
) -> crate::PkgResult<()> {
    let Some(pk_hex) = doc.public_key.as_deref() else {
        return Err(sig_error(
            name,
            ver,
            "missing public_key for Ed25519 signature",
            "Ed25519 release signatures must declare their 32-byte hex public_key.",
        ));
    };
    let pk_norm = enforce_pinned_pubkey(pk_hex, trusted_pubkeys, name, ver, "Ed25519")?;
    let Some(pk) = decode_hex_fixed::<32>(&pk_norm) else {
        return Err(sig_error(
            name,
            ver,
            "invalid Ed25519 public_key hex",
            "Ed25519 public_key must be 64 hex characters.",
        ));
    };
    let Some(sig) = decode_hex_fixed::<64>(doc.signature.trim()) else {
        return Err(sig_error(
            name,
            ver,
            "invalid Ed25519 signature hex",
            "Ed25519 signature must be 128 hex characters.",
        ));
    };
    if !ed25519_verify(&pk, payload, &sig) {
        return Err(sig_error(
            name,
            ver,
            "invalid Ed25519 release signature",
            "Cryptographic Ed25519 verification failed for artifact.tar.gz.",
        ));
    }
    Ok(())
}

fn verify_mldsa87_fields(
    pk_hex: Option<&str>,
    sig_hex: Option<&str>,
    name: &str,
    ver: &str,
    payload: &[u8],
    trusted_pubkeys: Option<&[String]>,
) -> crate::PkgResult<()> {
    let (Some(pk_s), Some(sig_s)) = (pk_hex, sig_hex) else {
        return Err(sig_error(
            name,
            ver,
            "missing ML-DSA-87 public_key or signature",
            "Post-quantum ML-DSA-87 signatures require both pqc_public_key and pqc_signature.",
        ));
    };
    let pk_norm = enforce_pinned_pubkey(pk_s, trusted_pubkeys, name, ver, "ML-DSA-87")?;
    let Some(pk) = from_hex(&pk_norm).filter(|b| b.len() == MLDSA87_PK_LEN) else {
        return Err(sig_error(
            name,
            ver,
            "invalid ML-DSA-87 public_key hex",
            "ML-DSA-87 public key must be 2,592 hex-encoded bytes.",
        ));
    };
    let Some(sig) = from_hex(sig_s.trim()).filter(|b| b.len() == MLDSA87_SIG_LEN) else {
        return Err(sig_error(
            name,
            ver,
            "invalid ML-DSA-87 signature hex",
            "ML-DSA-87 signature must be 4,627 hex-encoded bytes.",
        ));
    };
    if !mldsa87_verify_ctx(&pk, payload, RELEASE_V3_PQC_CTX, &sig) {
        return Err(sig_error(
            name,
            ver,
            "invalid ML-DSA-87 release signature",
            "Cryptographic ML-DSA-87 verification failed for artifact.tar.gz.",
        ));
    }
    Ok(())
}

fn verify_lms_doc(
    doc: &ReleaseSignatureDoc,
    name: &str,
    ver: &str,
    payload: &[u8],
    trusted_pubkeys: Option<&[String]>,
) -> crate::PkgResult<()> {
    let pk_s = doc
        .pqc_public_key
        .as_deref()
        .or(doc.public_key.as_deref())
        .unwrap_or("");
    let pk_norm = enforce_pinned_pubkey(pk_s, trusted_pubkeys, name, ver, "LMS-SHA256/192")?;
    let sig_s = doc.pqc_signature.as_deref().unwrap_or(&doc.signature);
    let (Some(pk), Some(sig)) = (from_hex(&pk_norm), from_hex(sig_s.trim())) else {
        return Err(sig_error(
            name,
            ver,
            "invalid LMS-SHA256/192 key or signature hex",
            "LMS-SHA256/192 release verification requires valid hex key and signature.",
        ));
    };
    if !lms_sha256_192_verify(&pk, payload, &sig) {
        return Err(sig_error(
            name,
            ver,
            "invalid LMS-SHA256/192 release signature",
            "NIST SP 800-208 LMS-SHA256/192 verification failed for artifact.tar.gz.",
        ));
    }
    Ok(())
}

/// Verify that an extracted package directory's `tree_sha256` matches `verified.tree_sha256`.
pub(crate) fn verify_extracted_tree(
    name: &str,
    ver: &str,
    extracted_dir: &Path,
    expected_tree_sha256: &str,
) -> crate::PkgResult<String> {
    let actual = super::hash_tree_sha256(extracted_dir)?;
    if actual != expected_tree_sha256 {
        return Err(sig_error(
            name,
            ver,
            "extracted tree_sha256 mismatch against signature.json",
            "Extracted archive contents differ from the signed tree_sha256.",
        ));
    }
    Ok(actual)
}

pub(crate) fn missing_signature_error(name: &str, ver: &str) -> Box<Diagnostic> {
    sig_error(
        name,
        ver,
        "missing required signature.json",
        "Signature verification is required, but signature.json was not found.",
    )
}

/// Public helper for sibling `fetch::protocol` error construction.
pub(crate) fn sig_error_public(name: &str, ver: &str, why: &str, detail: &str) -> Box<Diagnostic> {
    sig_error(name, ver, why, detail)
}

/// Verify a downloaded HTTPS registry tarball against an optional `signature.json`,
/// honoring both `[registries.<name>]` pinned keys and `PRPL_TRUSTED_PUBKEYS`.
pub(crate) fn verify_downloaded_https_release_with_policy(
    name: &str,
    ver: &str,
    archive_path: &Path,
    sig_path: Option<&Path>,
    pinned_pubkeys: &[String],
    require_sig: bool,
) -> crate::PkgResult<Option<VerifiedRelease>> {
    let mut merged_keys = pinned_pubkeys.to_vec();
    if let Some(env_keys) = env_trusted_pubkeys() {
        merged_keys.extend(env_keys);
    }
    let trusted = (!merged_keys.is_empty()).then_some(merged_keys);
    let required = require_sig || env_requires_signature() || trusted.is_some();
    let Some(sig_file) = sig_path else {
        if required {
            return Err(missing_signature_error(name, ver));
        }
        return Ok(None);
    };
    let archive_bytes = std::fs::read(archive_path).map_err(|_| {
        Box::new(prpl_diag::dependencies::archive_extraction(
            "pkg.toml", 1, name, ver,
        ))
    })?;
    let sig_bytes = std::fs::read(sig_file).map_err(|_| {
        Box::new(prpl_diag::dependencies::archive_extraction(
            "pkg.toml", 1, name, ver,
        ))
    })?;
    let verified = verify_release_signature(
        name,
        ver,
        &archive_bytes,
        &sig_bytes,
        trusted.as_deref(),
        required,
    )?;
    Ok(Some(verified))
}

/// Verify a downloaded HTTPS registry tarball against an optional downloaded `signature.json`.
#[allow(dead_code)]
pub(crate) fn verify_downloaded_https_release(
    name: &str,
    ver: &str,
    archive_path: &Path,
    sig_path: Option<&Path>,
) -> crate::PkgResult<Option<VerifiedRelease>> {
    verify_downloaded_https_release_with_policy(name, ver, archive_path, sig_path, &[], false)
}

/// Verify a local directory registry release (`signature.json` + `artifact.tar.gz`) if present or required.
pub(crate) fn verify_local_registry_release(
    name: &str,
    ver: &str,
    pkg_dir: &Path,
) -> crate::PkgResult<Option<VerifiedRelease>> {
    let sig_path = pkg_dir.join("signature.json");
    let archive_path = pkg_dir.join("artifact.tar.gz");
    let trusted = env_trusted_pubkeys();
    let required = env_requires_signature();
    if !sig_path.is_file() {
        if required {
            return Err(missing_signature_error(name, ver));
        }
        return Ok(None);
    }
    let sig_bytes = std::fs::read(&sig_path).map_err(|_| {
        sig_error(
            name,
            ver,
            "cannot read signature.json",
            "Failed to read release signature metadata from local registry.",
        )
    })?;
    let archive_bytes = std::fs::read(&archive_path).map_err(|_| {
        sig_error(
            name,
            ver,
            "missing artifact.tar.gz for signed release",
            "signature.json is present but artifact.tar.gz could not be read.",
        )
    })?;
    let verified = verify_release_signature(
        name,
        ver,
        &archive_bytes,
        &sig_bytes,
        trusted.as_deref(),
        required,
    )?;
    Ok(Some(verified))
}

/// Return `true` when `pkg_dir` is a packed local-registry release (has `artifact.tar.gz`
/// without unpacked `pkg.toml` or `.prpl` sources directly inside `pkg_dir`).
pub(crate) fn is_packed_local_release(pkg_dir: &Path) -> bool {
    if !pkg_dir.join("artifact.tar.gz").is_file() || pkg_dir.join("pkg.toml").is_file() {
        return false;
    }
    !std::fs::read_dir(pkg_dir).is_ok_and(|rd| {
        rd.flatten()
            .any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("prpl"))
    })
}

/// Enforce any active `[[freeze]]` / `[workspace.freeze]` rule in `base_dir` against a fetched dep.
pub(crate) fn enforce_fetched_freeze(
    name: &str,
    spec: &crate::manifest::DetailedDep,
    base_dir: &Path,
    fetched: &super::FetchedDep,
) -> crate::PkgResult<()> {
    if !crate::manifest::has_manifest(base_dir) {
        return Ok(());
    }
    let Ok(manifest) = crate::manifest::load_manifest(base_dir) else {
        return Ok(());
    };
    let ws_root = crate::resolver::find_workspace_root(base_dir);
    let ws_freezes = if ws_root == base_dir {
        manifest
            .workspace
            .as_ref()
            .map(|w| w.freeze.clone())
            .unwrap_or_default()
    } else {
        crate::manifest::load_manifest(&ws_root)
            .ok()
            .and_then(|m| m.workspace.map(|w| w.freeze))
            .unwrap_or_default()
    };
    let mut diags = Vec::new();
    let freezes = crate::resolver::collect_freezes(&manifest, &ws_freezes, "pkg.toml", &mut diags);
    if let Some(err) = diags.into_iter().next() {
        return Err(Box::new(err));
    }
    if freezes.is_empty() {
        return Ok(());
    }
    let (pkg_name, ver_opt) = resolve_fetched_identity(name, spec, &fetched.root_dir);
    let Some(actual_ver) = ver_opt else {
        return Ok(());
    };
    if let Some(frz) = crate::resolver::find_matching_freeze(&freezes, &pkg_name, &actual_ver)
        && actual_ver != frz.version
    {
        let root_name = manifest
            .package
            .as_ref()
            .map_or("root", |p| p.name.as_str());
        return Err(Box::new(prpl_diag::resolution::incompatible_requirement(
            "pkg.toml",
            root_name,
            &pkg_name,
            &actual_ver,
            &frz.identity,
            &frz.version,
            &frz.reason,
        )));
    }
    Ok(())
}

fn resolve_fetched_identity(
    alias: &str,
    spec: &crate::manifest::DetailedDep,
    root_dir: &Path,
) -> (String, Option<semver::Version>) {
    if let Ok(dep_manifest) = crate::manifest::load_manifest(root_dir)
        && let Some(pkg) = dep_manifest.package
    {
        return (pkg.name, semver::Version::parse(&pkg.version).ok());
    }
    let pkg_name = spec.package.as_deref().unwrap_or(alias).to_owned();
    let ver = spec
        .version
        .as_deref()
        .and_then(|v| semver::Version::parse(v).ok());
    (pkg_name, ver)
}

fn sig_error(name: &str, ver: &str, title: &str, detail: &str) -> Box<Diagnostic> {
    Box::new(prpl_diag::dependencies::private_fetch(
        "pkg.toml",
        1,
        name,
        ver,
        &format!("{title}: {detail}"),
    ))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    super::hex_lower(&h.finalize())
}

fn decode_hex_fixed<const N: usize>(hex: &str) -> Option<[u8; N]> {
    if hex.len() != N * 2 {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = [0u8; N];
    for (slot, chunk) in out.iter_mut().zip(bytes.chunks_exact(2)) {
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
