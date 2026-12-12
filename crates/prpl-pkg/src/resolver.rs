//! Major-version identities (`name@major`), Minimal Version Selection (`S-PKG-15`),
//! workspace monorepo resolution & non-loosening inheritance (`S-PKG-22..25`),
//! and audited per-package version freezing (`E053`, `W004`).

use crate::licenses::merge_non_loosening_license_policy;
use crate::manifest::{
    Capabilities, ComplianceConfig, FreezeRule, LicensePolicy, Manifest, MemoryContract,
    check_plain_english_sentences, load_manifest,
};
use prpl_diag::Diagnostic;
use semver::Version;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

/// Compute the PRPL major-version package identity (`name@major`, `S-PKG-12`).
pub fn package_identity(name: &str, version: &Version) -> String {
    format!("{name}@{}", version.major)
}

/// Normalize a freeze rule target (`"tls"` or `"tls@1"`) using its frozen version.
pub fn normalize_freeze_identity(pkg: &str, version: &Version) -> String {
    if pkg.contains('@') {
        pkg.to_owned()
    } else {
        package_identity(pkg, version)
    }
}

/// Metadata for a single available package release in a registry or local graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryRelease {
    /// Package name.
    pub name: String,
    /// Exact `SemVer` version.
    pub version: Version,
    /// Package owner.
    pub owner: Option<String>,
    /// SPDX license expression.
    pub license: Option<String>,
    /// Transitive dependencies as `(dep_name, min_version)`.
    pub deps: BTreeMap<String, Version>,
    /// Required capabilities.
    pub capabilities: Capabilities,
    /// Memory contract.
    pub memory_contract: MemoryContract,
    /// Optional security advisory fixed in a newer version of this major line.
    pub security_advisory_fixed_in: Option<Version>,
}

/// One package selected by MVS resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPackage {
    /// Major-version identity (`name@major`).
    pub identity: String,
    /// Package name.
    pub name: String,
    /// Selected `SemVer` version.
    pub version: Version,
    /// Owner metadata.
    pub owner: Option<String>,
    /// SPDX license metadata.
    pub license: Option<String>,
    /// Whether locked by an audited freeze rule.
    pub frozen: bool,
    /// Mandatory plain-English freeze reason when `frozen == true`.
    pub freeze_reason: Option<String>,
    /// Effective capabilities.
    pub capabilities: Capabilities,
    /// Resolved memory contract.
    pub memory_contract: MemoryContract,
    /// Resolved dependency identities (`name@major`).
    pub deps: Vec<String>,
}

/// Complete MVS resolution result.
#[derive(Debug, Clone, Default)]
pub struct Resolution {
    /// Selected packages keyed deterministically by `identity` (`name@major`).
    pub packages: BTreeMap<String, ResolvedPackage>,
    /// Errors (`E053`, `E050`) and warnings (`W004`) produced during resolution.
    pub diags: Vec<Diagnostic>,
}

/// In-memory or external package catalog queried by MVS.
#[derive(Debug, Clone, Default)]
pub struct PackageIndex {
    releases: BTreeMap<(String, Version), RegistryRelease>,
}

impl PackageIndex {
    /// Insert one available package release into the index.
    pub fn insert(&mut self, rel: RegistryRelease) {
        self.releases
            .insert((rel.name.clone(), rel.version.clone()), rel);
    }

    /// Look up an exact `(name, version)` release.
    pub fn get(&self, name: &str, version: &Version) -> Option<&RegistryRelease> {
        self.releases.get(&(name.to_owned(), version.clone()))
    }

    /// Find the highest available version in the same major line as `current`.
    pub fn latest_in_major(&self, name: &str, major: u64) -> Option<&RegistryRelease> {
        self.releases
            .iter()
            .filter(|((n, v), _)| n == name && v.major == major)
            .max_by(|((_, a), _), ((_, b), _)| a.cmp(b))
            .map(|(_, r)| r)
    }

    /// Check whether any newer version in the same major line fixes a security advisory.
    pub fn newer_security_fix(&self, name: &str, current: &Version) -> Option<Version> {
        self.releases
            .iter()
            .filter(|((n, v), _)| n == name && v.major == current.major && v > current)
            .filter_map(|((_, _), rel)| rel.security_advisory_fixed_in.clone())
            .filter(|fix_ver| fix_ver > current)
            .min()
    }
}

/// Validated active freeze rule keyed by `name@major`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveFreeze {
    /// Target major identity (`name@major`).
    pub identity: String,
    /// Exact frozen version.
    pub version: Version,
    /// Plain-English audit reason (<= 20 words).
    pub reason: String,
    /// Optional issue reference.
    pub issue: Option<String>,
}

/// Collect and validate inline `freeze = true`, `[[freeze]]`, and `[workspace.freeze]` (`E053`).
pub fn collect_freezes(
    manifest: &Manifest,
    workspace_freezes: &[FreezeRule],
    file: &str,
    diags: &mut Vec<Diagnostic>,
) -> BTreeMap<String, ActiveFreeze> {
    let mut map: BTreeMap<String, ActiveFreeze> = BTreeMap::new();

    for (name, spec) in &manifest.dependencies {
        let d = spec.detailed();
        if !d.freeze {
            continue;
        }
        let Some(ver_str) = &d.version else {
            diags.push(e053(
                file,
                format!("freeze on '{name}' requires an exact version"),
                "Inline freeze needs an explicit SemVer version.",
                "Add version = \"X.Y.Z\" alongside freeze = true.",
            ));
            continue;
        };
        let rule = FreezeRule {
            package: name.clone(),
            version: ver_str.clone(),
            reason: d.reason.unwrap_or_default(),
            issue: d.issue,
        };
        insert_freeze_rule(&rule, file, &mut map, diags);
    }

    for rule in workspace_freezes.iter().chain(&manifest.freeze) {
        insert_freeze_rule(rule, file, &mut map, diags);
    }
    map
}

fn insert_freeze_rule(
    rule: &FreezeRule,
    file: &str,
    map: &mut BTreeMap<String, ActiveFreeze>,
    diags: &mut Vec<Diagnostic>,
) {
    if rule.reason.trim().is_empty() {
        diags.push(e053(
            file,
            format!("freeze on '{}' is missing a reason", rule.package),
            "Every package freeze requires a plain-English audit reason.",
            "Add reason = \"...\" under 20 words explaining why it is frozen.",
        ));
        return;
    }
    if let Err(words) = check_plain_english_sentences(&rule.reason) {
        diags.push(e053(
            file,
            format!("freeze reason for '{}' has {words} words", rule.package),
            "Freeze reasons must obey the 20-word plain-English limit.",
            "Shorten the freeze reason to 20 words or fewer.",
        ));
        return;
    }
    let Ok(version) = Version::parse(&rule.version) else {
        diags.push(e053(
            file,
            format!(
                "invalid freeze version '{}' for '{}'",
                rule.version, rule.package
            ),
            "Frozen version must be a valid SemVer 2.0.0 string.",
            "Write an exact SemVer version like \"1.4.2\".",
        ));
        return;
    };
    let identity = normalize_freeze_identity(&rule.package, &version);
    if let Some(prev) = map.get(&identity)
        && prev.version != version
    {
        diags.push(e053(
            file,
            format!(
                "conflicting freeze versions for '{identity}': {} vs {version}",
                prev.version
            ),
            "One package identity cannot be frozen to two different versions.",
            "Align workspace and package freeze versions.",
        ));
        return;
    }
    map.insert(
        identity.clone(),
        ActiveFreeze {
            identity,
            version,
            reason: rule.reason.clone(),
            issue: rule.issue.clone(),
        },
    );
}

type SelectedMap = BTreeMap<String, (String, Version)>;

/// Resolve transitive dependencies via deterministic Minimal Version Selection (`S-PKG-15`),
/// supporting side-by-side major versions (`S-PKG-12`) and audited freezes (`E053`, `W004`).
pub fn resolve_mvs(
    root_name: &str,
    root_deps: &BTreeMap<String, Version>,
    index: &PackageIndex,
    freezes: &BTreeMap<String, ActiveFreeze>,
    file: &str,
) -> Resolution {
    let mut diags = Vec::new();
    let mut selected: SelectedMap = BTreeMap::new();
    let mut queue: VecDeque<(String, String, Version)> = VecDeque::new();

    for (dep_name, ver) in root_deps {
        queue.push_back((root_name.to_owned(), dep_name.clone(), ver.clone()));
    }

    while let Some((requester, dep_name, req_ver)) = queue.pop_front() {
        let id = package_identity(&dep_name, &req_ver);
        if let Some(frz) = freezes.get(&id)
            && req_ver > frz.version
        {
            diags.push(e053(
                file,
                format!(
                    "'{requester}' requires {dep_name} {req_ver}, conflicting with freeze on {id} at {}",
                    frz.version
                ),
                format!("Freeze reason: {}", frz.reason),
                "Unfreeze the package or lower the conflicting dependency requirement.",
            ));
            continue;
        }

        let target_ver = freezes
            .get(&id)
            .map_or_else(|| req_ver.clone(), |f| f.version.clone());

        let should_expand = if let Some((_, cur_ver)) = selected.get_mut(&id) {
            if target_ver > *cur_ver {
                *cur_ver = target_ver.clone();
                true
            } else {
                false
            }
        } else {
            selected.insert(id.clone(), (dep_name.clone(), target_ver.clone()));
            true
        };

        if should_expand {
            let Some(rel) = index.get(&dep_name, &target_ver) else {
                diags.push(Diagnostic::error(
                    "E050",
                    file,
                    1,
                    format!("package '{dep_name}' version {target_ver} not found"),
                    format!("Requested by '{requester}', but missing from the package index."),
                    "Check the version number or registry configuration.",
                ));
                continue;
            };
            for (child_name, child_ver) in &rel.deps {
                queue.push_back((id.clone(), child_name.clone(), child_ver.clone()));
            }
        }
    }

    let packages = finalize_resolved_packages(&selected, index, freezes, file, &mut diags);
    Resolution { packages, diags }
}

fn finalize_resolved_packages(
    selected: &SelectedMap,
    index: &PackageIndex,
    freezes: &BTreeMap<String, ActiveFreeze>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) -> BTreeMap<String, ResolvedPackage> {
    let mut packages = BTreeMap::new();
    for (id, (name, ver)) in selected {
        let Some(rel) = index.get(name, ver) else {
            continue;
        };
        let frz = freezes.get(id);
        if let Some(f) = frz
            && let Some(fix_ver) = index.newer_security_fix(name, &f.version)
        {
            diags.push(Diagnostic::warning(
                "W004",
                file,
                1,
                format!(
                    "frozen package '{id}' at {} has security fix in {fix_ver}",
                    f.version
                ),
                format!("Current freeze reason: {}", f.reason),
                format!("Review and upgrade '{id}' to {fix_ver} when safe."),
            ));
        }
        let dep_ids: Vec<String> = rel
            .deps
            .iter()
            .map(|(dn, dv)| package_identity(dn, dv))
            .collect();
        packages.insert(
            id.clone(),
            ResolvedPackage {
                identity: id.clone(),
                name: name.clone(),
                version: ver.clone(),
                owner: rel.owner.clone(),
                license: rel.license.clone(),
                frozen: frz.is_some(),
                freeze_reason: frz.map(|f| f.reason.clone()),
                capabilities: rel.capabilities.clone(),
                memory_contract: rel.memory_contract.clone(),
                deps: dep_ids,
            },
        );
    }
    packages
}

/// Merge workspace `[workspace.compliance]` with a member's `[compliance]`
/// without allowing the member to loosen workspace gates (`S-PKG-24`).
pub fn merge_non_loosening_compliance(
    ws: &ComplianceConfig,
    member: &ComplianceConfig,
) -> ComplianceConfig {
    ComplianceConfig {
        format: stricter_gate(&ws.format, &member.format),
        max_fn_lines: ws.max_fn_lines.min(member.max_fn_lines),
        max_complexity: ws.max_complexity.min(member.max_complexity),
        max_nesting: ws.max_nesting.min(member.max_nesting),
        taint: stricter_gate(&ws.taint, &member.taint),
        secrets: "error".to_owned(),
        weak_crypto: "error".to_owned(),
        max_file_lines: ws.max_file_lines.min(member.max_file_lines),
        max_params: ws.max_params.min(member.max_params),
        max_escape_hatches: ws.max_escape_hatches.min(member.max_escape_hatches),
    }
}

fn stricter_gate(a: &str, b: &str) -> String {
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

/// Loaded workspace monorepo with inherited member policies (`S-PKG-22..25`).
#[derive(Debug, Clone)]
pub struct LoadedWorkspace {
    /// Workspace root directory.
    pub root_dir: PathBuf,
    /// Root `pkg.toml` manifest.
    pub root_manifest: Manifest,
    /// Loaded member manifests with effective non-loosening compliance & license policies.
    pub members: BTreeMap<String, WorkspaceMember>,
}

/// One resolved member of a workspace.
#[derive(Debug, Clone)]
pub struct WorkspaceMember {
    /// Relative member path from workspace root.
    pub rel_path: String,
    /// Absolute member directory.
    pub dir: PathBuf,
    /// Raw member manifest.
    pub manifest: Manifest,
    /// Effective merged compliance config.
    pub effective_compliance: ComplianceConfig,
    /// Effective merged license policy.
    pub effective_licenses: LicensePolicy,
}

/// Load a workspace from `root_dir` and enforce non-loosening policy inheritance (`S-PKG-22..25`).
pub fn load_workspace(root_dir: &Path) -> Result<LoadedWorkspace, Vec<Diagnostic>> {
    let root_manifest = load_manifest(root_dir).map_err(|d| vec![*d])?;
    let Some(ws) = &root_manifest.workspace else {
        return Err(vec![Diagnostic::error(
            "E050",
            root_dir.join("pkg.toml").display().to_string(),
            1,
            "missing [workspace] table",
            "Expected a workspace manifest with a [workspace] section.",
            "Add [workspace] with members = [...] to root pkg.toml.",
        )]);
    };

    let mut diags = Vec::new();
    let mut members = BTreeMap::new();
    let mut seen_names = BTreeSet::new();
    let mut sorted_members = ws.members.clone();
    sorted_members.sort();

    for rel in sorted_members {
        let dir = root_dir.join(&rel);
        match load_manifest(&dir) {
            Ok(m) => {
                let name = m
                    .package
                    .as_ref()
                    .map_or_else(|| rel.clone(), |p| p.name.clone());
                if !seen_names.insert(name.clone()) {
                    diags.push(Diagnostic::error(
                        "E014",
                        dir.join("pkg.toml").display().to_string(),
                        1,
                        format!("duplicate workspace member name '{name}'"),
                        "Two workspace members share the same package name.",
                        "Give each workspace member a unique package.name.",
                    ));
                    continue;
                }
                let effective_compliance = ws.compliance.as_ref().map_or_else(
                    || m.compliance.clone(),
                    |wc| merge_non_loosening_compliance(wc, &m.compliance),
                );
                let effective_licenses = ws.licenses.as_ref().map_or_else(
                    || m.licenses.clone(),
                    |wl| merge_non_loosening_license_policy(wl, &m.licenses),
                );
                members.insert(
                    name,
                    WorkspaceMember {
                        rel_path: rel,
                        dir,
                        manifest: m,
                        effective_compliance,
                        effective_licenses,
                    },
                );
            }
            Err(d) => diags.push(*d),
        }
    }

    if !diags.is_empty() {
        return Err(diags);
    }
    Ok(LoadedWorkspace {
        root_dir: root_dir.to_path_buf(),
        root_manifest,
        members,
    })
}

fn e053(
    file: &str,
    msg: impl Into<String>,
    why: impl Into<String>,
    fix: impl Into<String>,
) -> Diagnostic {
    Diagnostic::error("E053", file, 1, msg, why, fix)
}
