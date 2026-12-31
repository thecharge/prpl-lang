//! Complete deterministic `prpl.lock` v1 schema, offline `--frozen` verification (`E033`),
//! `--check` freshness check, and `--upgrade` diffing (`S-PKG-16..17`).

use crate::fetch::{FetchedSource, hash_tree_sha256};
use crate::manifest::{Capabilities, MemoryContract};
use crate::resolver::{ActiveFreeze, PackageIndex, ResolvedPackage};
use prpl_diag::Diagnostic;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// Current lockfile format version.
pub const LOCKFILE_VERSION: u32 = 1;

/// Dependency cache shared by lock verification and frozen compilation.
pub fn dependency_cache(dir: &Path) -> std::path::PathBuf {
    dir.join(prpl_constants::CACHE_DIR_NAME)
        .join(prpl_constants::DEPENDENCY_CACHE_NAME)
}

/// Complete `prpl.lock` v1 document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lockfile {
    /// Must equal `1`.
    pub lockfile_version: u32,
    /// Compatible PRPL toolchain range.
    pub prpl_toolchain: String,
    /// Root or workspace member entries (`[[root]]`).
    #[serde(default)]
    pub root: Vec<LockedRoot>,
    /// Locked direct and transitive packages (`[[package]]`).
    #[serde(default)]
    pub package: Vec<LockedPackage>,
}

/// One root/workspace member recorded in `prpl.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedRoot {
    /// Package name.
    pub name: String,
    /// Package `SemVer` version.
    pub version: String,
    /// Deterministic SHA-256 of exported public API surface.
    pub api_sha256: String,
    /// Workspace member manifest and local PRPL files, including private bodies and tests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_sha256: Option<String>,
}

/// Record the same package inputs for the workspace lock and command checks.
pub fn workspace_roots(ws: &crate::LoadedWorkspace) -> crate::PkgResult<Vec<LockedRoot>> {
    let mut roots = Vec::new();
    for member in ws.members.values() {
        if let Some(pkg) = &member.manifest.package {
            let (loaded, _) = crate::load_package(&member.dir, &pkg.name, false);
            let surface = crate::extract_api_surface(&loaded, &member.manifest);
            roots.push(LockedRoot {
                name: pkg.name.clone(),
                version: pkg.version.clone(),
                api_sha256: surface.api_sha256(),
                source_sha256: Some(member_digest(&member.dir)?),
            });
        }
    }
    Ok(roots)
}

// Match the loader's package directory. Builds may add binaries or trace files beside the source.
fn member_digest(dir: &Path) -> crate::PkgResult<String> {
    let mut diags = Vec::new();
    let mut names = crate::loader::collect_prpl_filenames(dir, &mut diags);
    if let Some(err) = diags.pop() {
        return Err(Box::new(err));
    }
    names.push(prpl_constants::MANIFEST_FILE.to_owned());
    names.sort();
    let mut digest = Sha256::new();
    for name in names {
        let bytes = std::fs::read(dir.join(&name)).map_err(|_| {
            Box::new(prpl_diag::dependencies::unreadable_hash_file(
                name.clone(),
                1,
            ))
        })?;
        digest.update(name.as_bytes());
        digest.update([0]);
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    Ok(format!("{:x}", digest.finalize()))
}

/// Source provenance inside `prpl.lock`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedSource {
    /// Registry URL/path if registry dependency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
    /// Git URL if git dependency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git: Option<String>,
    /// Exact pinned git commit SHA.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Optional git monorepo subdir.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subdir: Option<String>,
    /// Local path if path dependency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl From<&FetchedSource> for LockedSource {
    fn from(src: &FetchedSource) -> Self {
        match src {
            FetchedSource::Path { path } => Self {
                path: Some(path.clone()),
                ..Self::default()
            },
            FetchedSource::Registry { registry, .. } => Self {
                registry: Some(crate::fetch::sanitize_url_for_storage(registry)),
                ..Self::default()
            },
            FetchedSource::Git {
                git,
                commit,
                subdir,
                ..
            } => Self {
                git: Some(crate::fetch::sanitize_url_for_storage(git)),
                commit: Some(commit.clone()),
                subdir: subdir.clone(),
                ..Self::default()
            },
        }
    }
}

/// One locked dependency entry in `prpl.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedPackage {
    /// Major-version identity (`name@major`).
    pub identity: String,
    /// Exact `SemVer` version.
    pub version: String,
    /// Verified package owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// Verified SPDX license expression.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// True if pinned by an audited freeze rule.
    #[serde(default)]
    pub frozen: bool,
    /// Mandatory plain-English freeze reason when `frozen == true`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freeze_reason: Option<String>,
    /// Source provenance.
    pub source: LockedSource,
    /// Deterministic SHA-256 of the package file tree.
    pub tree_sha256: String,
    /// Deterministic SHA-256 of the source/release artifact.
    pub artifact_sha256: String,
    /// Optional cryptographic publisher provenance URI.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    /// Effective attenuated capabilities.
    pub capabilities: Capabilities,
    /// Resolved package memory contract.
    pub memory_contract: MemoryContract,
    /// Sorted dependency identities (`name@major`).
    #[serde(default)]
    pub deps: Vec<String>,
}

impl LockedPackage {
    /// Return `true` when this locked package carries a `prpl-release-v3` post-quantum provenance.
    #[must_use]
    pub fn is_pqc_provenance(&self) -> bool {
        self.provenance
            .as_deref()
            .is_some_and(|p| p.starts_with("prpl-release-v3:"))
    }
}

/// Structured diff emitted by `prpl lock` and `prpl lock --upgrade`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LockDiff {
    /// Newly added package identities.
    pub added: Vec<String>,
    /// Removed package identities.
    pub removed: Vec<String>,
    /// Upgraded packages `(identity, old_version, new_version)`.
    pub upgraded: Vec<(String, String, String)>,
    /// Packages whose capability requirements changed.
    pub capability_changes: Vec<String>,
    /// Packages whose `[memory]` contract changed.
    pub memory_changes: Vec<String>,
    /// Frozen packages kept pinned during upgrade `(identity, version, reason)`.
    pub kept_frozen: Vec<(String, String, String)>,
}

impl Lockfile {
    /// Serialize deterministically to canonical TOML (sorted roots & packages).
    pub fn to_canonical_toml(&self) -> crate::PkgResult<String> {
        let mut norm = self.clone();
        norm.root.sort_by(|a, b| a.name.cmp(&b.name));
        norm.package
            .sort_by(|a, b| a.identity.cmp(&b.identity).then(a.version.cmp(&b.version)));
        for p in &mut norm.package {
            p.deps.sort();
        }
        toml::to_string_pretty(&norm)
            .map_err(|err| Box::new(prpl_diag::lockfile::serialize_lock("prpl.lock", 1, &err)))
    }

    /// Parse and validate schema version from TOML text.
    pub fn from_toml(src: &str, file: &str) -> crate::PkgResult<Self> {
        let parsed: Self = toml::from_str(src)
            .map_err(|err| Box::new(prpl_diag::lockfile::parse_lock(file, 1, &err)))?;
        if parsed.lockfile_version != LOCKFILE_VERSION {
            return Err(Box::new(prpl_diag::lockfile::lock_version(
                file,
                1,
                parsed.lockfile_version,
            )));
        }
        Ok(parsed)
    }

    /// Deterministic SHA-256 digest of the canonical lockfile text (for binary embedding).
    pub fn sha256_hex(&self) -> crate::PkgResult<String> {
        let canonical = self.to_canonical_toml()?;
        let mut h = Sha256::new();
        h.update(canonical.as_bytes());
        let mut out = String::with_capacity(64);
        for b in h.finalize() {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
        }
        Ok(out)
    }
}

/// Build a `LockedPackage` from a resolved MVS node and fetched hashes.
pub fn build_locked_package(
    pkg: &ResolvedPackage,
    source: LockedSource,
    tree_sha256: String,
    artifact_sha256: String,
    provenance: Option<String>,
) -> LockedPackage {
    let mut deps = pkg.deps.clone();
    deps.sort();
    LockedPackage {
        identity: pkg.identity.clone(),
        version: pkg.version.to_string(),
        owner: pkg.owner.clone(),
        license: pkg.license.clone(),
        frozen: pkg.frozen,
        freeze_reason: pkg.freeze_reason.clone(),
        source,
        tree_sha256,
        artifact_sha256,
        provenance,
        capabilities: pkg.capabilities.clone(),
        memory_contract: pkg.memory_contract.clone(),
        deps,
    }
}

/// Compute structured diff between two lockfiles (`old -> new`).
pub fn diff_lockfiles(old: &Lockfile, new: &Lockfile) -> LockDiff {
    let old_map: BTreeMap<&str, &LockedPackage> = old
        .package
        .iter()
        .map(|p| (p.identity.as_str(), p))
        .collect();
    let new_map: BTreeMap<&str, &LockedPackage> = new
        .package
        .iter()
        .map(|p| (p.identity.as_str(), p))
        .collect();

    let mut diff = LockDiff::default();
    for (id, np) in &new_map {
        match old_map.get(id) {
            None => diff.added.push((*id).to_owned()),
            Some(op) => {
                if op.version != np.version {
                    diff.upgraded
                        .push(((*id).to_owned(), op.version.clone(), np.version.clone()));
                }
                if op.capabilities != np.capabilities {
                    diff.capability_changes.push((*id).to_owned());
                }
                if op.memory_contract != np.memory_contract {
                    diff.memory_changes.push((*id).to_owned());
                }
                if np.frozen {
                    diff.kept_frozen.push((
                        (*id).to_owned(),
                        np.version.clone(),
                        np.freeze_reason.clone().unwrap_or_default(),
                    ));
                }
            }
        }
    }
    for id in old_map.keys() {
        if !new_map.contains_key(id) {
            diff.removed.push((*id).to_owned());
        }
    }
    diff
}

fn check_locked_entry(
    id: &str,
    exp_pkg: &LockedPackage,
    cur_map: &BTreeMap<&str, &LockedPackage>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    match cur_map.get(id) {
        None => diags.push(prpl_diag::lockfile::missing_dependency(file, id)),
        Some(cur_pkg) if cur_pkg.version != exp_pkg.version => {
            diags.push(prpl_diag::lockfile::stale_dependency(
                file,
                id,
                &cur_pkg.version,
                &exp_pkg.version,
            ));
        }
        Some(cur_pkg)
            if cur_pkg.tree_sha256 != exp_pkg.tree_sha256
                || cur_pkg.source != exp_pkg.source
                || cur_pkg.artifact_sha256 != exp_pkg.artifact_sha256 =>
        {
            diags.push(prpl_diag::lockfile::cached_tree(file, id));
        }
        _ => {}
    }
}

/// Verify offline frozen build (`prpl lock --check` / `prpl build --frozen`, `E033`):
/// ensures every expected dependency is present in `lockfile`, matches expected versions,
/// and every cached directory's live `tree_sha256` matches the recorded digest.
pub fn verify_frozen_lockfile(
    lockfile: &Lockfile,
    expected: &Lockfile,
    cached_dirs: &BTreeMap<String, &Path>,
    file: &str,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if lockfile.root != expected.root {
        diags.push(prpl_diag::lockfile::workspace_roots(file));
    }
    let cur_map: BTreeMap<&str, &LockedPackage> = lockfile
        .package
        .iter()
        .map(|p| (p.identity.as_str(), p))
        .collect();
    let exp_map: BTreeMap<&str, &LockedPackage> = expected
        .package
        .iter()
        .map(|p| (p.identity.as_str(), p))
        .collect();

    for (id, exp_pkg) in &exp_map {
        check_locked_entry(id, exp_pkg, &cur_map, file, &mut diags);
    }

    for id in cur_map.keys() {
        if !exp_map.contains_key(id) {
            diags.push(prpl_diag::lockfile::missing_dependency(file, id));
        }
    }

    for pkg in &lockfile.package {
        if exp_map
            .get(pkg.identity.as_str())
            .is_some_and(|exp| exp.tree_sha256 != pkg.tree_sha256)
        {
            continue;
        }
        if let Some(dir) = cached_dirs.get(&pkg.identity) {
            match hash_tree_sha256(dir) {
                Ok(actual) if actual != pkg.tree_sha256 => {
                    diags.push(prpl_diag::lockfile::cached_tree(file, &pkg.identity));
                }
                Err(d) => diags.push(*d),
                _ => {}
            }
        }
    }

    diags
}

/// Upgrade unlocked packages in `lockfile` within their same major identity (respecting freezes)
/// and report `W004` when a newer security fix exists above a frozen version.
pub fn upgrade_lockfile(
    current: &Lockfile,
    index: &PackageIndex,
    freezes: &BTreeMap<String, ActiveFreeze>,
    target_filter: Option<&str>,
    file: &str,
) -> (Lockfile, LockDiff, Vec<Diagnostic>) {
    let mut next = current.clone();
    let mut diags = Vec::new();

    for pkg in &mut next.package {
        let name = pkg
            .identity
            .split('@')
            .next()
            .unwrap_or(&pkg.identity)
            .to_owned();
        if let Some(filter) = target_filter
            && filter != name
            && filter != pkg.identity
        {
            continue;
        }
        let Ok(cur_ver) = Version::parse(&pkg.version) else {
            continue;
        };
        if let Some(frz) = freezes.get(&pkg.identity) {
            pkg.frozen = true;
            pkg.freeze_reason = Some(frz.reason.clone());
            if let Some(fix_ver) = index.newer_security_fix(&name, &frz.version) {
                diags.push(prpl_diag::lockfile::frozen_package(
                    file,
                    1,
                    &pkg.identity,
                    &frz.version,
                    &fix_ver,
                    &frz.reason,
                ));
            }
            continue;
        }
        if let Some(latest) = index.latest_in_major(&name, cur_ver.major)
            && latest.version > cur_ver
        {
            pkg.version = latest.version.to_string();
            pkg.capabilities.clone_from(&latest.capabilities);
            pkg.memory_contract.clone_from(&latest.memory_contract);
            pkg.owner.clone_from(&latest.owner);
            pkg.license.clone_from(&latest.license);
        }
    }

    let diff = diff_lockfiles(current, &next);
    (next, diff, diags)
}
