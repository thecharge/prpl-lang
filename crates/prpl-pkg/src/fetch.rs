//! Deterministic dependency source fetchers for local `path`, private/public
//! `[registries]`, and `git` (`branch`/`tag`/`rev`/`release` + monorepo `subdir`)
//! pinned to exact commit SHA, `tree_sha256`, and `artifact_sha256`.

pub mod protocol;
mod registry;
mod signature;

pub use protocol::{
    RegistryEntryRef, RekorBundle, SparseIndexEntry, hydrate_from_mirror_tarball,
    parse_sparse_index, rekor_leaf_hash, resolve_keyring_token, resolve_sparse_index_version,
    select_sparse_entry, sparse_index_path, verify_rekor_bundle,
};
pub use signature::{
    VerifiedRelease, canonical_release_payload, verify_release_signature,
    verify_release_signature_with_hmac_key,
};

use crate::manifest::{AuthEnvConfig, DetailedDep};
use semver::Version;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Options controlling offline mode, `[mirrors]`, and safe env-var `[auth]` bindings.
#[derive(Debug, Clone, Default)]
pub struct FetchOptions {
    /// Refuse network fetches and reuse only already-cached checkouts/artifacts.
    pub offline: bool,
    /// Enterprise/air-gapped URL prefix rewrites (`original_prefix -> mirror_prefix`).
    pub mirrors: BTreeMap<String, String>,
    /// Safe env-var name bindings (`registry_or_host -> AuthEnvConfig`).
    pub auth: BTreeMap<String, AuthEnvConfig>,
}

/// Return `true` if `url` contains embedded `userinfo@` credentials in a URL.
pub fn has_embedded_url_credentials(url: &str) -> bool {
    let trimmed = url.trim_matches(|c: char| matches!(c, '\'' | '"' | '<' | '>' | '(' | ')' | ','));
    let lower = trimmed.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.strip_prefix("ftp://"))
        .or_else(|| lower.strip_prefix("ftps://"))
        .or_else(|| lower.strip_prefix("git+https://"))
        .or_else(|| lower.strip_prefix("ssh://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    authority.contains('@')
}

/// Strip any embedded `userinfo@` credentials from `url` before writing `prpl.lock` or logs.
pub fn sanitize_url_for_storage(url: &str) -> String {
    for scheme in [
        "git+https://",
        "https://",
        "http://",
        "ftps://",
        "ftp://",
        "ssh://",
    ] {
        if let Some(pos) = url.to_ascii_lowercase().find(scheme) {
            let prefix = &url[..pos];
            let rest = &url[pos + scheme.len()..];
            let end_auth = rest.find(['/', '?', '#', '\'', '"']).unwrap_or(rest.len());
            let authority = &rest[..end_auth];
            if let Some((_, host)) = authority.rsplit_once('@') {
                return format!("{prefix}{scheme}{host}{}", &rest[end_auth..]);
            }
        }
    }
    url.to_owned()
}

/// Scrub credential-bearing URLs and known secret env values from diagnostic text.
pub fn scrub_credentials(input: &str) -> String {
    scrub_credentials_with_opts(input, None)
}

fn scrub_credentials_with_opts(input: &str, opts: Option<&FetchOptions>) -> String {
    let mut out = String::with_capacity(input.len());
    for tok in input.split_inclusive(char::is_whitespace) {
        let trimmed = tok.trim_end();
        let trailing = &tok[trimmed.len()..];
        if has_embedded_url_credentials(trimmed) {
            out.push_str(&sanitize_url_for_storage(trimmed));
        } else {
            out.push_str(trimmed);
        }
        out.push_str(trailing);
    }
    let mut keys: Vec<String> = prpl_constants::DEFAULT_SECRET_ENV_KEYS
        .iter()
        .map(|key| (*key).to_owned())
        .collect();
    if let Some(o) = opts {
        for a in o.auth.values() {
            if let Some(k) = &a.token_env {
                keys.push(k.clone());
            }
        }
    }
    for key in keys {
        if let Ok(secret) = std::env::var(&key)
            && secret.len() >= 6
            && out.contains(&secret)
        {
            out = out.replace(&secret, "[REDACTED]");
        }
    }
    out
}

fn rewrite_mirror(url: &str, mirrors: &BTreeMap<String, String>) -> String {
    for (prefix, replacement) in mirrors {
        if let Some(rest) = url.strip_prefix(prefix.as_str()) {
            return format!("{replacement}{rest}");
        }
    }
    url.to_owned()
}

/// Provenance record describing the fetched dependency source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchedSource {
    /// Local filesystem path relative to importer.
    Path {
        /// Original path string.
        path: String,
    },
    /// Package fetched from a named or default registry.
    Registry {
        /// Registry URL or directory root.
        registry: String,
        /// Resolved `SemVer` version string.
        version: String,
    },
    /// Git repository pinned to exact immutable commit SHA.
    Git {
        /// Original git URL.
        git: String,
        /// Resolved 40-hex commit SHA.
        commit: String,
        /// Optional monorepo subdirectory.
        subdir: Option<String>,
        /// Optional release tag selector resolved to this commit.
        release: Option<String>,
    },
}

/// Materialized dependency tree with deterministic SHA-256 hashes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedDep {
    /// Local directory containing the fetched package files (`pkg.toml` + `.prpl`).
    pub root_dir: PathBuf,
    /// Resolved source provenance.
    pub source: FetchedSource,
    /// Deterministic SHA-256 of the sorted package file tree.
    pub tree_sha256: String,
    /// Deterministic SHA-256 of the source archive/release artifact.
    pub artifact_sha256: String,
}

/// Compute a deterministic SHA-256 hash over every file in `dir` (sorted by relative path),
/// skipping `.git` and `target` directories.
pub fn hash_tree_sha256(dir: &Path) -> crate::PkgResult<String> {
    if !dir.is_dir() {
        return Err(Box::new(prpl_diag::dependencies::missing_hash_directory(
            dir.display().to_string(),
            1,
        )));
    }
    let mut files = Vec::new();
    collect_files_recursive(dir, dir, &mut files);
    files.sort();

    let mut hasher = Sha256::new();
    for rel in files {
        hasher.update(rel.as_bytes());
        hasher.update([0u8]);
        let bytes = fs::read(dir.join(&rel)).map_err(|_| {
            Box::new(prpl_diag::dependencies::unreadable_hash_file(
                rel.clone(),
                1,
            ))
        })?;
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn collect_files_recursive(root: &Path, cur: &Path, acc: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name == ".git" || name == "target" {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_files_recursive(root, &path, acc);
        } else if ft.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            acc.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Fetch a dependency from `path`, local/mock/HTTPS `[registries]`, or `git`
/// (`branch`/`tag`/`rev`/`release` + `subdir`).
pub fn fetch_dependency(
    name: &str,
    spec: &DetailedDep,
    base_dir: &Path,
    registries: &BTreeMap<String, String>,
    cache_dir: &Path,
) -> crate::PkgResult<FetchedDep> {
    fetch_dependency_with_options(
        name,
        spec,
        base_dir,
        registries,
        cache_dir,
        &FetchOptions::default(),
    )
}

/// Fetch a dependency with explicit offline, `[mirrors]`, and safe env-var `[auth]` options.
pub fn fetch_dependency_with_options<R: RegistryEntryRef>(
    name: &str,
    spec: &DetailedDep,
    base_dir: &Path,
    registries: &BTreeMap<String, R>,
    cache_dir: &Path,
    opts: &FetchOptions,
) -> crate::PkgResult<FetchedDep> {
    let fetched = if let Some(rel_path) = &spec.path {
        let resolved = base_dir.join(rel_path);
        let tree_sha256 = hash_tree_sha256(&resolved)?;
        FetchedDep {
            root_dir: resolved,
            source: FetchedSource::Path {
                path: rel_path.clone(),
            },
            artifact_sha256: tree_sha256.clone(),
            tree_sha256,
        }
    } else if let Some(git_url) = &spec.git {
        fetch_git_dep(name, git_url, spec, cache_dir, opts)?
    } else if let Some(ver) = &spec.version {
        fetch_registry_dep(name, ver, spec, registries, cache_dir, opts)?
    } else {
        return Err(Box::new(prpl_diag::dependencies::missing_source(
            "pkg.toml", 1, name,
        )));
    };
    signature::enforce_fetched_freeze(name, spec, base_dir, &fetched)?;
    Ok(fetched)
}

fn fetch_registry_dep<R: RegistryEntryRef>(
    name: &str,
    ver: &str,
    spec: &DetailedDep,
    registries: &BTreeMap<String, R>,
    cache_dir: &Path,
    opts: &FetchOptions,
) -> crate::PkgResult<FetchedDep> {
    validate_safe_dep_name(name)?;
    validate_safe_semver(ver)?;
    let (reg_name, reg_cfg) =
        protocol::resolve_registry_for_dep(name, spec.registry.as_deref(), registries)?;
    let merged_opts = protocol::merge_registry_fetch_options(&reg_name, &reg_cfg, opts);
    if let Some(hydrated) = try_offline_mirror_dep(name, ver, &reg_cfg, cache_dir, &merged_opts)? {
        return Ok(hydrated);
    }
    let reg_root = rewrite_mirror(&reg_cfg.url, &merged_opts.mirrors);
    if has_embedded_url_credentials(&reg_root) {
        return Err(Box::new(prpl_diag::dependencies::registry_credentials(
            "pkg.toml", 1, &reg_name,
        )));
    }
    if reg_root.starts_with("https://") || reg_root.starts_with("http://") {
        return fetch_https_registry_dep(
            name,
            ver,
            &reg_name,
            &reg_root,
            &reg_cfg,
            cache_dir,
            &merged_opts,
        );
    }
    fetch_local_registry_dep(name, ver, &reg_root, &reg_cfg.url, cache_dir)
}

fn try_offline_mirror_dep(
    name: &str,
    ver: &str,
    reg_cfg: &crate::manifest::RegistryConfig,
    cache_dir: &Path,
    opts: &FetchOptions,
) -> crate::PkgResult<Option<FetchedDep>> {
    if !opts.offline {
        return Ok(None);
    }
    let mirror_path = reg_cfg
        .mirror_tarball
        .clone()
        .or_else(|| std::env::var(prpl_constants::env::MIRROR_TARBALL).ok());
    if let Some(mirror) = mirror_path.filter(|s| !s.is_empty()) {
        return Ok(Some(protocol::hydrate_from_mirror_tarball(
            name,
            ver,
            Path::new(&mirror),
            reg_cfg,
            cache_dir,
        )?));
    }
    Ok(None)
}

fn fetch_local_registry_dep(
    name: &str,
    ver: &str,
    reg_root: &str,
    raw_url: &str,
    cache_dir: &Path,
) -> crate::PkgResult<FetchedDep> {
    let pkg_dir = Path::new(reg_root).join(name).join(ver);
    let verified = signature::verify_local_registry_release(name, ver, &pkg_dir)?;
    let safe_name = name.replace('/', "_");
    let (root_dir, tree_sha256, artifact_sha256) = if signature::is_packed_local_release(&pkg_dir) {
        let archive_path = pkg_dir.join("artifact.tar.gz");
        let key = short_hash(&format!("{reg_root}:{name}:{ver}"));
        let staged_dir = cache_dir.join(format!("reg_{safe_name}_{ver}_{key}"));
        registry::stage(&staged_dir, |dir| {
            extract_registry_tarball(name, ver, &archive_path, dir)
        })?;
        let tree = if let Some(v) = &verified {
            signature::verify_extracted_tree(name, ver, &staged_dir, &v.tree_sha256)?
        } else {
            hash_tree_sha256(&staged_dir)?
        };
        let art = verified.as_ref().map_or_else(
            || compute_registry_artifact_hash(&pkg_dir, &tree),
            |v| v.archive_sha256.clone(),
        );
        (staged_dir, tree, art)
    } else {
        let tree = hash_tree_sha256(&pkg_dir)?;
        let art = verified.as_ref().map_or_else(
            || compute_registry_artifact_hash(&pkg_dir, &tree),
            |v| v.archive_sha256.clone(),
        );
        (pkg_dir, tree, art)
    };
    Ok(FetchedDep {
        root_dir,
        source: FetchedSource::Registry {
            registry: sanitize_url_for_storage(raw_url),
            version: ver.to_owned(),
        },
        tree_sha256,
        artifact_sha256,
    })
}

fn fetch_https_registry_dep(
    name: &str,
    ver: &str,
    reg_name: &str,
    reg_url: &str,
    reg_cfg: &crate::manifest::RegistryConfig,
    cache_dir: &Path,
    opts: &FetchOptions,
) -> crate::PkgResult<FetchedDep> {
    let key = short_hash(&format!("{reg_url}:{name}:{ver}"));
    let safe_name = name.replace('/', "_");
    let pkg_dir = cache_dir.join(format!("reg_{safe_name}_{ver}_{key}"));
    if !(opts.offline && pkg_dir.is_dir()) {
        if opts.offline {
            return Err(Box::new(prpl_diag::dependencies::offline_registry(
                "pkg.toml", 1, name, ver,
            )));
        }
        registry::stage(&pkg_dir, |dir| {
            download_https_registry_tarball(name, ver, reg_name, reg_url, reg_cfg, dir, opts)
        })?;
    }
    let tree_sha256 = hash_tree_sha256(&pkg_dir)?;
    let artifact_sha256 = compute_registry_artifact_hash(&pkg_dir, &tree_sha256);
    Ok(FetchedDep {
        root_dir: pkg_dir,
        source: FetchedSource::Registry {
            registry: sanitize_url_for_storage(reg_url),
            version: ver.to_owned(),
        },
        tree_sha256,
        artifact_sha256,
    })
}

fn validate_safe_semver(ver: &str) -> crate::PkgResult<()> {
    if ver.contains('/')
        || ver.contains('\\')
        || ver.contains("..")
        || ver.contains('"')
        || Version::parse(ver).is_err()
    {
        return Err(Box::new(prpl_diag::dependencies::invalid_version(
            "pkg.toml", 1, ver,
        )));
    }
    Ok(())
}

fn escape_curl_value(raw: &str) -> crate::PkgResult<String> {
    if raw.bytes().any(|b| b == b'\n' || b == b'\r' || b == 0) {
        return Err(Box::new(prpl_diag::dependencies::unsafe_curl_config(
            "pkg.toml", 1,
        )));
    }
    Ok(raw.replace('\\', "\\\\").replace('"', "\\\""))
}

fn build_curl_config(url: &str, reg_name: &str, opts: &FetchOptions) -> crate::PkgResult<String> {
    build_curl_config_with_keyring(url, reg_name, None, opts)
}

fn build_curl_config_with_keyring(
    url: &str,
    reg_name: &str,
    keyring_service: Option<&str>,
    opts: &FetchOptions,
) -> crate::PkgResult<String> {
    use std::fmt::Write as _;
    let auth_cfg = opts.auth.get(reg_name).or_else(|| opts.auth.get("default"));
    let safe_url = escape_curl_value(url)?;
    let mut cfg = format!("url = \"{safe_url}\"\n");
    let token = resolve_secret_env(
        auth_cfg.and_then(|a| a.token_env.as_deref()),
        prpl_constants::env::REGISTRY_TOKEN,
    )
    .or_else(|| keyring_service.and_then(protocol::resolve_keyring_token));
    if let Some(tok) = token {
        if !url.starts_with("https://") && !registry::loopback_http(url) {
            return Err(Box::new(prpl_diag::dependencies::insecure_registry(
                "pkg.toml", 1, reg_name,
            )));
        }
        let safe_tok = escape_curl_value(&tok)?;
        let _ = writeln!(cfg, "header = \"Authorization: Bearer {safe_tok}\"");
    }
    for (flag, env_opt, fallback) in [
        (
            "cert",
            auth_cfg.and_then(|a| a.tls_cert_env.as_deref()),
            prpl_constants::env::TLS_CERT,
        ),
        (
            "key",
            auth_cfg.and_then(|a| a.tls_key_env.as_deref()),
            prpl_constants::env::TLS_KEY,
        ),
        (
            "cacert",
            auth_cfg.and_then(|a| a.tls_ca_env.as_deref()),
            prpl_constants::env::TLS_CA,
        ),
    ] {
        if let Some(val) = resolve_secret_env(env_opt, fallback) {
            let safe_val = escape_curl_value(&val)?;
            let _ = writeln!(cfg, "{flag} = \"{safe_val}\"");
        }
    }
    Ok(cfg)
}

fn download_https_registry_tarball(
    name: &str,
    ver: &str,
    reg_name: &str,
    reg_url: &str,
    reg_cfg: &crate::manifest::RegistryConfig,
    pkg_dir: &Path,
    opts: &FetchOptions,
) -> crate::PkgResult<()> {
    let archive_path = pkg_dir.join("artifact.tar.gz");
    let url = format!(
        "{}/{name}/{ver}/artifact.tar.gz",
        reg_url.trim_end_matches('/')
    );
    let cfg_stdin =
        build_curl_config_with_keyring(&url, reg_name, reg_cfg.keyring_service.as_deref(), opts)?;
    let proto_arg = if url.starts_with("https://") {
        "=https"
    } else {
        "=https,http"
    };
    let mut curl = Command::new("curl");
    curl.args(["--disable", "--globoff"]);
    if registry::loopback_http(&url) {
        curl.args(["--noproxy", "*"]);
    }
    let mut child = curl
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--proto",
            proto_arg,
            "--output",
            archive_path.to_str().unwrap_or(""),
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| {
            Box::new(prpl_diag::dependencies::curl_invocation(
                "pkg.toml", 1, reg_name,
            ))
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg_stdin.as_bytes());
    }
    let out = child.wait_with_output().map_err(|_| {
        Box::new(prpl_diag::dependencies::fetch_aborted(
            "pkg.toml", 1, name, ver,
        ))
    })?;
    if !out.status.success() {
        let stderr = scrub_credentials_with_opts(&String::from_utf8_lossy(&out.stderr), Some(opts));
        return Err(Box::new(prpl_diag::dependencies::private_fetch(
            "pkg.toml",
            1,
            name,
            ver,
            stderr.trim(),
        )));
    }
    protocol::verify_and_extract_https_release(
        name,
        ver,
        reg_name,
        reg_url,
        reg_cfg,
        &archive_path,
        pkg_dir,
        opts,
    )
}

fn validate_tar_entry_path(name: &str, ver: &str, entry_path: &str) -> crate::PkgResult<()> {
    if entry_path.is_empty()
        || entry_path.contains('\0')
        || entry_path.starts_with('/')
        || entry_path.starts_with('\\')
    {
        return Err(Box::new(prpl_diag::dependencies::unsafe_archive_entry(
            "pkg.toml", 1, name, ver, entry_path,
        )));
    }
    for comp in Path::new(entry_path).components() {
        if matches!(
            comp,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        ) {
            return Err(Box::new(prpl_diag::dependencies::unsafe_archive_entry(
                "pkg.toml", 1, name, ver, entry_path,
            )));
        }
    }
    Ok(())
}

fn list_archive(name: &str, ver: &str, path: &str, mode: &str) -> crate::PkgResult<Vec<u8>> {
    let output = Command::new("tar")
        .args([mode, path])
        .output()
        .map_err(|_| {
            Box::new(prpl_diag::dependencies::archive_inspection(
                "pkg.toml", 1, name, ver,
            ))
        })?;
    if !output.status.success() {
        return Err(Box::new(prpl_diag::dependencies::archive_listing(
            "pkg.toml", 1, name, ver,
        )));
    }
    Ok(output.stdout)
}

fn extract_registry_tarball(
    name: &str,
    ver: &str,
    archive_path: &Path,
    pkg_dir: &Path,
) -> crate::PkgResult<()> {
    // Reject Tar Slip, symlinks/hardlinks, device/FIFO nodes, and spaces/-> tricks (RS7).
    let archive_str = archive_path.to_str().unwrap_or("");
    let verbose = list_archive(name, ver, archive_str, "-tvzf")?;
    let names = list_archive(name, ver, archive_str, "-tzf")?;
    for line in String::from_utf8_lossy(&verbose).lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let kind = trimmed.as_bytes()[0];
        if kind != b'-' && kind != b'd' {
            return Err(Box::new(prpl_diag::dependencies::unsafe_archive_entry(
                "pkg.toml", 1, name, ver, trimmed,
            )));
        }
    }
    for entry_path in String::from_utf8_lossy(&names).lines() {
        validate_tar_entry_path(name, ver, entry_path.trim_end_matches('\r'))?;
    }
    let untar = Command::new("tar")
        .args([
            "-xzf",
            archive_str,
            "--no-same-owner",
            "--no-same-permissions",
            "-C",
            pkg_dir.to_str().unwrap_or(""),
        ])
        .output();
    if !untar.is_ok_and(|o| o.status.success()) {
        return Err(Box::new(prpl_diag::dependencies::archive_extraction(
            "pkg.toml", 1, name, ver,
        )));
    }
    Ok(())
}

fn resolve_secret_env(configured: Option<&str>, fallback: &str) -> Option<String> {
    let key = configured.unwrap_or(fallback);
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

fn short_hash(s: &str) -> String {
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    hex_lower(&h.finalize())
}

fn compute_registry_artifact_hash(pkg_dir: &Path, fallback_tree_hash: &str) -> String {
    let artifact = pkg_dir.join("artifact.tar.gz");
    if let Ok(bytes) = fs::read(&artifact) {
        let mut h = Sha256::new();
        h.update(&bytes);
        hex_lower(&h.finalize())
    } else {
        fallback_tree_hash.to_owned()
    }
}

fn validate_safe_dep_name(name: &str) -> crate::PkgResult<()> {
    let valid_seg = |seg: &str| {
        !seg.is_empty()
            && !seg.starts_with('-')
            && !seg.contains("..")
            && seg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    };
    if let Some((scope, pkg)) = name.split_once('/') {
        if let Some(org) = scope.strip_prefix('@')
            && valid_seg(org)
            && valid_seg(pkg)
        {
            return Ok(());
        }
        return Err(Box::new(prpl_diag::dependencies::invalid_name(
            "pkg.toml", 1, name,
        )));
    }
    if !valid_seg(name) {
        return Err(Box::new(prpl_diag::dependencies::invalid_name(
            "pkg.toml", 1, name,
        )));
    }
    Ok(())
}

fn validate_safe_git_arg(val: &str, label: &str) -> crate::PkgResult<()> {
    if val.is_empty() || val.starts_with('-') || val.chars().any(char::is_control) {
        return Err(Box::new(prpl_diag::dependencies::unsafe_git_argument(
            "pkg.toml", 1, label, val,
        )));
    }
    Ok(())
}

fn resolve_safe_subdir(checkout_dir: &Path, subdir: Option<&str>) -> crate::PkgResult<PathBuf> {
    let Some(sub) = subdir else {
        return Ok(checkout_dir.to_path_buf());
    };
    let sub_p = Path::new(sub);
    if sub_p.is_absolute()
        || sub_p
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(Box::new(prpl_diag::dependencies::unsafe_git_subdir(
            "pkg.toml", 1, sub,
        )));
    }
    let joined = checkout_dir.join(sub_p);
    if let (Ok(base), Ok(target)) = (fs::canonicalize(checkout_dir), fs::canonicalize(&joined))
        && !target.starts_with(&base)
    {
        return Err(Box::new(prpl_diag::dependencies::escaping_subdir(
            "pkg.toml", 1, sub,
        )));
    }
    Ok(joined)
}

fn ensure_git_checkout(
    name: &str,
    effective_url: &str,
    cache_dir: &Path,
    checkout_dir: &Path,
    opts: &FetchOptions,
) -> crate::PkgResult<()> {
    if opts.offline {
        if !checkout_dir.join(".git").exists() {
            return Err(Box::new(prpl_diag::dependencies::offline_git(
                "pkg.toml", 1, name,
            )));
        }
        return Ok(());
    }
    if checkout_dir.exists() {
        let _ = fs::remove_dir_all(checkout_dir);
    }
    fs::create_dir_all(cache_dir)
        .map_err(|_| Box::new(prpl_diag::dependencies::dependency_cache("pkg.toml", 1)))?;
    run_git(
        cache_dir,
        &[
            "-c",
            "protocol.file.allow=user",
            "clone",
            "--quiet",
            "--no-recurse-submodules",
            "--",
            effective_url,
            checkout_dir.to_str().unwrap_or(""),
        ],
        name,
        opts,
    )?;
    Ok(())
}

fn fetch_git_dep(
    name: &str,
    git_url: &str,
    spec: &DetailedDep,
    cache_dir: &Path,
    opts: &FetchOptions,
) -> crate::PkgResult<FetchedDep> {
    validate_safe_dep_name(name)?;
    validate_safe_git_arg(git_url, "url")?;
    if has_embedded_url_credentials(git_url) {
        return Err(Box::new(prpl_diag::dependencies::git_credentials(
            "pkg.toml", 1, name,
        )));
    }
    let effective_url = rewrite_mirror(git_url, &opts.mirrors);
    let url_hash = short_hash(&effective_url);
    let checkout_dir = cache_dir.join(format!("git_{name}_{url_hash}"));
    ensure_git_checkout(name, &effective_url, cache_dir, &checkout_dir, opts)?;

    let target_ref = resolve_git_target_ref(&checkout_dir, spec, name, opts)?;
    validate_safe_git_arg(&target_ref, "ref")?;
    run_git(
        &checkout_dir,
        &["checkout", "--quiet", &target_ref, "--"],
        name,
        opts,
    )?;

    let commit = run_git(&checkout_dir, &["rev-parse", "HEAD"], name, opts)?;
    let root_dir = resolve_safe_subdir(&checkout_dir, spec.subdir.as_deref())?;
    let tree_sha256 = hash_tree_sha256(&root_dir)?;
    let mut art_hasher = Sha256::new();
    art_hasher.update(commit.as_bytes());
    art_hasher.update(b":");
    art_hasher.update(tree_sha256.as_bytes());
    let artifact_sha256 = hex_lower(&art_hasher.finalize());

    Ok(FetchedDep {
        root_dir,
        source: FetchedSource::Git {
            git: sanitize_url_for_storage(git_url),
            commit,
            subdir: spec.subdir.clone(),
            release: spec.release.clone(),
        },
        tree_sha256,
        artifact_sha256,
    })
}

fn resolve_git_target_ref(
    repo_dir: &Path,
    spec: &DetailedDep,
    name: &str,
    opts: &FetchOptions,
) -> crate::PkgResult<String> {
    if let Some(rev) = &spec.rev {
        return Ok(rev.clone());
    }
    if let Some(tag) = &spec.tag {
        return Ok(tag.clone());
    }
    if let Some(branch) = &spec.branch {
        return Ok(branch.clone());
    }
    if let Some(rel) = &spec.release {
        return resolve_git_release_tag(repo_dir, rel, name, opts);
    }
    Ok("HEAD".to_owned())
}

fn resolve_git_release_tag(
    repo_dir: &Path,
    selector: &str,
    name: &str,
    opts: &FetchOptions,
) -> crate::PkgResult<String> {
    if selector != "latest-stable" && selector != "rc" {
        return Ok(selector.to_owned());
    }
    let tags_raw = run_git(repo_dir, &["tag", "--list"], name, opts)?;
    let mut candidates: Vec<(Version, String)> = Vec::new();
    for line in tags_raw.lines() {
        let tag = line.trim();
        let stripped = tag.strip_prefix('v').unwrap_or(tag);
        if let Ok(ver) = Version::parse(stripped) {
            let matches_sel = if selector == "latest-stable" {
                ver.pre.is_empty()
            } else {
                ver.pre.as_str().starts_with("rc")
            };
            if matches_sel {
                candidates.push((ver, tag.to_owned()));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    candidates.pop().map(|(_, tag)| tag).ok_or_else(|| {
        Box::new(prpl_diag::dependencies::missing_release(
            "pkg.toml", 1, selector, name,
        ))
    })
}

fn run_git(
    cwd: &Path,
    args: &[&str],
    dep_name: &str,
    opts: &FetchOptions,
) -> crate::PkgResult<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(cwd)
        .env(prpl_constants::env::GIT_TERMINAL_PROMPT, "0")
        .args(args);

    let auth_cfg = opts.auth.get(dep_name).or_else(|| opts.auth.get("git"));
    let askpass_guard = prepare_git_askpass(auth_cfg);
    if let Some((_, ref script_path, ref token_env_name)) = askpass_guard {
        cmd.env(prpl_constants::env::GIT_ASKPASS, script_path)
            .env(prpl_constants::env::ACTIVE_GIT_TOKEN_ENV, token_env_name);
    }
    if let Some(ssh_key) = resolve_secret_env(
        auth_cfg.and_then(|a| a.ssh_key_env.as_deref()),
        prpl_constants::env::SSH_KEY,
    ) {
        let safe_key = ssh_key.replace('\'', "'\\''");
        cmd.env(
            prpl_constants::env::GIT_SSH_COMMAND,
            format!("ssh -i '{safe_key}' -o BatchMode=yes -o IdentitiesOnly=yes"),
        );
    }

    let out = cmd.output().map_err(|_| {
        Box::new(prpl_diag::dependencies::git_invocation(
            "pkg.toml", 1, dep_name,
        ))
    })?;
    drop(askpass_guard);
    if !out.status.success() {
        let stderr =
            scrub_credentials_with_opts(String::from_utf8_lossy(&out.stderr).trim(), Some(opts));
        let subcmd = args
            .iter()
            .find(|a| !a.starts_with('-') && !a.contains('='))
            .copied()
            .unwrap_or("command");
        return Err(Box::new(prpl_diag::dependencies::git_failure(
            "pkg.toml", 1, subcmd, dep_name, &stderr,
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn is_safe_env_var_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().enumerate().all(|(i, b)| {
            if i == 0 {
                b.is_ascii_uppercase() || b == b'_'
            } else {
                b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'
            }
        })
}

fn prepare_git_askpass(
    auth_cfg: Option<&AuthEnvConfig>,
) -> Option<(tempfile::TempDir, PathBuf, String)> {
    let env_name = auth_cfg
        .and_then(|a| a.token_env.as_deref())
        .unwrap_or(prpl_constants::env::GIT_TOKEN);
    if !is_safe_env_var_name(env_name) {
        return None;
    }
    std::env::var(env_name).ok().filter(|v| !v.is_empty())?;
    let dir = tempfile::Builder::new()
        .prefix("prpl_askpass_")
        .tempdir()
        .ok()?;
    let script_path = dir.path().join("askpass.sh");
    let script = "#!/bin/sh\ncase \"$1\" in\n  *Username*|*username*) printf '%s\\n' \"x-access-token\" ;;\n  *) printenv \"$PRPL_ACTIVE_GIT_TOKEN_ENV\" ;;\nesac\n";
    fs::write(&script_path, script).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700));
        let _ = fs::set_permissions(&script_path, fs::Permissions::from_mode(0o700));
    }
    Some((dir, script_path, env_name.to_owned()))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod transport_tests;
