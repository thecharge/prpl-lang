//! `pkg.toml` manifest parser and validator (`E050`, `S-PKG-1..29`).

use prpl_diag::{Diagnostic, check_ste_sentence};
use semver::{Version, VersionReq};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub use prpl_config::manifest::{
    AuthEnvConfig, Author, BuildConfig, Capabilities, ComplianceConfig, DepSpec, DetailedDep,
    FreezeRule, LicenseException, LicensePolicy, Manifest, MemoryContract, PackageMeta,
    PointerBits, Provenance, RegistryConfig, RegistrySpec, ReleasePolicy, WorkspaceConfig,
};
pub use prpl_config::quality::{
    ArchitectureConfig, ArchitectureRule, QualityConfig, QualityProfile, ResolvedQualityThresholds,
};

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
    crate::manifest_schema::validate_raw_schema(toml_src, file)?;
    let manifest: Manifest = toml::from_str(toml_src)
        .map_err(|err| Box::new(prpl_diag::manifest::invalid_manifest(file, 1, &err)))?;
    let package = manifest.package.as_ref();
    validate_sources(
        file,
        package.and_then(|p| p.repository.as_deref()),
        package.and_then(|p| p.homepage.as_deref()),
        &manifest.registries,
        &manifest.mirrors,
        &manifest.dependencies,
        &manifest.auth,
    )?;
    Ok(manifest)
}

fn check_url(file: &str, field: &str, val: &str) -> crate::PkgResult<()> {
    if val.trim_start().starts_with('-') {
        return Err(Box::new(prpl_diag::manifest::unsafe_option(
            file, field, val,
        )));
    }
    if crate::fetch::has_embedded_url_credentials(val) {
        return Err(Box::new(prpl_diag::manifest::field_credentials(
            file, 1, field,
        )));
    }
    Ok(())
}

fn validate_sources(
    file: &str,
    repository: Option<&str>,
    homepage: Option<&str>,
    registries: &BTreeMap<String, RegistrySpec>,
    mirrors: &BTreeMap<String, String>,
    dependencies: &BTreeMap<String, DepSpec>,
    auth: &BTreeMap<String, AuthEnvConfig>,
) -> crate::PkgResult<()> {
    if let Some(url) = repository {
        check_url(file, "package.repository", url)?;
    }
    if let Some(url) = homepage {
        check_url(file, "package.homepage", url)?;
    }
    for (name, spec) in registries {
        validate_registry_spec(file, name, spec)?;
    }
    for (from_url, to_url) in mirrors {
        check_url(file, "mirrors.key", from_url)?;
        check_url(file, &format!("mirrors.{from_url}"), to_url)?;
    }
    for (name, dep) in dependencies {
        let d = dep.detailed();
        for (sub, opt) in [
            ("git", &d.git),
            ("branch", &d.branch),
            ("tag", &d.tag),
            ("rev", &d.rev),
        ] {
            if let Some(v) = opt {
                check_url(file, &format!("dependencies.{name}.{sub}"), v)?;
            }
        }
    }
    validate_auth_environment(auth, file)
}

fn validate_registry_spec(file: &str, name: &str, spec: &RegistrySpec) -> crate::PkgResult<()> {
    check_url(file, &format!("registries.{name}"), spec.url())?;
    let RegistrySpec::Config(cfg) = spec else {
        return Ok(());
    };
    if let Some(rekor) = &cfg.rekor_url {
        check_url(file, &format!("registries.{name}.rekor_url"), rekor)?;
    }
    for (sub, opt) in [
        ("token_env", &cfg.token_env),
        ("tls_cert_env", &cfg.tls_cert_env),
        ("tls_key_env", &cfg.tls_key_env),
        ("tls_ca_env", &cfg.tls_ca_env),
    ] {
        if let Some(var_name) = opt
            && !is_valid_env_var_name(var_name)
        {
            return Err(Box::new(prpl_diag::manifest::invalid_auth_variable(
                file, 1, name, sub,
            )));
        }
    }
    Ok(())
}

fn validate_auth_environment(
    bindings: &BTreeMap<String, AuthEnvConfig>,
    file: &str,
) -> crate::PkgResult<()> {
    for (name, auth) in bindings {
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
                return Err(Box::new(prpl_diag::manifest::invalid_auth_variable(
                    file, 1, name, sub,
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
    let src = fs::read_to_string(&path)
        .map_err(|_| Box::new(prpl_diag::manifest::read_manifest(&display, 1)))?;
    parse_manifest(&src, &display)
}

/// Treat a broken link or inaccessible manifest as a configuration error.
/// Only a genuinely absent directory entry allows script defaults.
pub fn has_manifest(dir: &Path) -> bool {
    !dir.join(prpl_constants::MANIFEST_FILE)
        .symlink_metadata()
        .is_err_and(|e| {
            matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::Unsupported
            )
        })
}

/// Read execution settings while preserving local packages without publishing metadata.
pub fn load_runtime_settings(
    dir: &Path,
) -> crate::PkgResult<prpl_config::manifest::RuntimeSettings> {
    let path = dir.join(prpl_constants::MANIFEST_FILE);
    let file = path.display().to_string();
    let source = fs::read_to_string(&path)
        .map_err(|_| Box::new(prpl_diag::manifest::read_manifest(&file, 1)))?;
    parse_runtime_settings(&source, &file)
}

/// Parse the same local settings in the browser and CLI.
pub fn parse_runtime_settings(
    source: &str,
    file: &str,
) -> crate::PkgResult<prpl_config::manifest::RuntimeSettings> {
    crate::manifest_schema::validate_raw_manifest(source, file)?;
    let manifest: prpl_config::manifest::RuntimeSettings =
        toml::from_str(source).map_err(|error| {
            let line = error.span().map_or(1, |span| {
                let prefix = source.get(..span.start).unwrap_or(source);
                let prefix = if span.start == source.len() {
                    prefix.trim_end()
                } else {
                    prefix
                };
                prefix.as_bytes().split(|&byte| byte == b'\n').count()
            });
            Box::new(prpl_diag::manifest::invalid_manifest(file, line, &error))
        })?;
    let package = manifest.package.as_ref();
    validate_sources(
        file,
        package.and_then(|p| p.repository.as_deref()),
        package.and_then(|p| p.homepage.as_deref()),
        &manifest.registries,
        &manifest.mirrors,
        &manifest.dependencies,
        &manifest.auth,
    )?;
    Ok(manifest)
}

/// Find the package lock owner from the source directory, regardless of the caller's working directory.
pub fn lock_directory(dir: &Path) -> crate::PkgResult<Option<std::path::PathBuf>> {
    let absolute = dir.canonicalize().unwrap_or_else(|_| dir.to_owned());
    let mut manifests = absolute
        .ancestors()
        .filter(|parent| parent.join(prpl_constants::MANIFEST_FILE).is_file());
    let Some(package) = manifests.next() else {
        return Ok(None);
    };
    for parent in manifests {
        if let Some(workspace) = load_manifest(parent)?.workspace {
            let root_file = parent
                .join(prpl_constants::MANIFEST_FILE)
                .display()
                .to_string();
            if let Ok(members) =
                crate::resolver::expand_workspace_members(parent, &workspace.members, &root_file)
                && members.iter().any(|member| {
                    parent
                        .join(member)
                        .canonicalize()
                        .is_ok_and(|path| path == package)
                })
            {
                return Ok(Some(parent.to_owned()));
            }
        }
    }
    Ok(Some(package.to_owned()))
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
            diags.push(prpl_diag::manifest::missing_package(file));
        }
        return diags;
    };

    validate_identity_and_version(pkg, file, &mut diags);
    validate_description_and_license(pkg, file, ctx, &mut diags);
    validate_authors_and_provenance(pkg, file, ctx, &mut diags);
    validate_release_policy(&manifest.release, file, ctx, &mut diags);
    validate_compliance_policy(&manifest.compliance.resolve(pkg.level), file, &mut diags);
    if let Some(dir) = ctx.pkg_dir {
        diags.extend(crate::resolver::enforce_manifest_freezes(
            dir,
            manifest,
            &[],
            file,
        ));
    }
    diags
}

/// Build the normative `E050` diagnostic when `compliance.taint` is set to `"off"` or invalid.
pub(crate) fn taint_policy_diag(file: &str, setting: &str) -> Diagnostic {
    prpl_diag::manifest::invalid_manifest(
        file,
        1,
        &format!("compliance.taint cannot be '{setting}' (must be 'error' or 'warn')"),
    )
}

fn validate_compliance_policy(
    compliance: &ComplianceConfig,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if compliance.secrets != "error" {
        diags.push(prpl_diag::manifest::secret_policy(
            file,
            &compliance.secrets,
        ));
    }
    if compliance.weak_crypto != "error" {
        diags.push(prpl_diag::manifest::weak_crypto_policy(
            file,
            &compliance.weak_crypto,
        ));
    }
    if !matches!(compliance.taint.as_str(), "error" | "warn") {
        diags.push(taint_policy_diag(file, &compliance.taint));
    }
}

fn validate_identity_and_version(pkg: &PackageMeta, file: &str, diags: &mut Vec<Diagnostic>) {
    if pkg.name.trim().is_empty()
        || !pkg
            .name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        diags.push(prpl_diag::manifest::invalid_name(file));
    }
    if Version::parse(&pkg.version).is_err() {
        diags.push(prpl_diag::manifest::invalid_version(file, &pkg.version));
    }
    if let Some(range) = &pkg.prpl
        && VersionReq::parse(range).is_err()
    {
        diags.push(prpl_diag::manifest::spec_range(file, range));
    }
    if let Some(ed) = &pkg.edition
        && ed != "2026"
    {
        diags.push(prpl_diag::manifest::invalid_edition(file, ed));
    }
    if !(1..=3).contains(&pkg.level) {
        diags.push(prpl_diag::manifest::invalid_level(file, pkg.level));
    }
    if let Some(notice) = &pkg.deprecated
        && !notice.trim().is_empty()
    {
        diags.push(prpl_diag::workspace::deprecated_dependency(
            file,
            1,
            &pkg.name,
            notice.clone(),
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
                diags.push(prpl_diag::manifest::description_length(file, words));
            }
        }
        _ if ctx.publish_mode => diags.push(prpl_diag::manifest::missing_description(file)),
        _ => {}
    }

    match &pkg.license {
        Some(expr) if !expr.trim().is_empty() => {
            if spdx::Expression::parse(expr).is_err() {
                diags.push(prpl_diag::manifest::spdx(file, expr));
            }
        }
        _ if ctx.publish_mode => diags.push(prpl_diag::manifest::missing_license(file)),
        _ => {}
    }

    if let (Some(lic_file), Some(dir)) = (&pkg.license_file, ctx.pkg_dir)
        && !dir.join(lic_file).is_file()
    {
        diags.push(prpl_diag::manifest::missing_license_file(file, lic_file));
    }
}

fn validate_authors_and_provenance(
    pkg: &PackageMeta,
    file: &str,
    ctx: &ValidationContext<'_>,
    diags: &mut Vec<Diagnostic>,
) {
    if ctx.publish_mode && pkg.owner.as_deref().unwrap_or("").trim().is_empty() {
        diags.push(prpl_diag::manifest::missing_owner(file));
    }
    if ctx.publish_mode && pkg.authors.is_empty() && pkg.maintainers.is_empty() {
        diags.push(prpl_diag::manifest::missing_authors(file));
    }
    for author in pkg.authors.iter().chain(&pkg.maintainers) {
        if author.name.trim().is_empty() {
            diags.push(prpl_diag::manifest::empty_author(file));
        }
        if let Some(role) = &author.role
            && !matches!(
                role.as_str(),
                "owner" | "creator" | "maintainer" | "contributor"
            )
        {
            diags.push(prpl_diag::manifest::unknown_role(file, role));
        }
    }
    validate_provenance(pkg, file, ctx, diags);
}

fn validate_provenance(
    pkg: &PackageMeta,
    file: &str,
    ctx: &ValidationContext<'_>,
    diags: &mut Vec<Diagnostic>,
) {
    if let Some(prov) = &pkg.provenance {
        if let Some(signing) = &prov.signing
            && !matches!(signing.as_str(), "sigstore" | "ssh" | "gpg")
        {
            diags.push(prpl_diag::manifest::signing_mode(file, signing));
        }
        if ctx.publish_mode && prov.require_clean_git && ctx.git_clean == Some(false) {
            diags.push(prpl_diag::manifest::dirty_tree(file));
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
        diags.push(prpl_diag::manifest::tag_placeholder(file));
    }
    if !matches!(rel.auto_version.as_str(), "compiler" | "manual") {
        diags.push(prpl_diag::manifest::auto_version(file, &rel.auto_version));
    }
    if let (Some(branch), Some(channel)) = (ctx.git_branch, ctx.release_channel) {
        if !rel.channels.iter().any(|c| c == channel) {
            diags.push(prpl_diag::manifest::channel(file, channel));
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
            diags.push(prpl_diag::manifest::release_branch(file, branch, channel));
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
