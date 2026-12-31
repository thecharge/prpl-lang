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

/// Walk up from `dir` to find an enclosing workspace root containing `dir`, if any (`PKG9`).
pub fn find_workspace_root(dir: &Path) -> PathBuf {
    let Ok(canon_dir) = std::fs::canonicalize(dir) else {
        return dir.to_path_buf();
    };
    let mut cur = canon_dir.as_path();
    loop {
        if crate::manifest::has_manifest(cur)
            && let Ok(m) = load_manifest(cur)
            && m.workspace.is_some()
            && (cur == canon_dir || workspace_contains_dir(cur, &canon_dir))
        {
            return cur.to_path_buf();
        }
        let Some(parent) = cur.parent() else {
            return dir.to_path_buf();
        };
        cur = parent;
    }
}

fn workspace_contains_dir(ws_root: &Path, canon_dir: &Path) -> bool {
    let Ok(ws) = load_workspace(ws_root) else {
        return false;
    };
    ws.members.values().any(|member| {
        std::fs::canonicalize(&member.dir)
            .ok()
            .is_some_and(|m| m == canon_dir)
    })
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
    /// Bare package name when the rule omitted `@major` (applies across all majors of this package).
    pub bare_package: Option<String>,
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
            diags.push(prpl_diag::resolution::exact_freeze(file, name));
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
        diags.push(prpl_diag::resolution::missing_reason(file, &rule.package));
        return;
    }
    if let Err(words) = check_plain_english_sentences(&rule.reason) {
        diags.push(prpl_diag::resolution::reason_length(
            file,
            &rule.package,
            words,
        ));
        return;
    }
    let Ok(version) = Version::parse(&rule.version) else {
        diags.push(prpl_diag::resolution::invalid_freeze(
            file,
            &rule.version,
            &rule.package,
        ));
        return;
    };
    let identity = normalize_freeze_identity(&rule.package, &version);
    if let Some(prev) = map.get(&identity)
        && prev.version != version
    {
        diags.push(prpl_diag::resolution::conflicting_freezes(
            file,
            &identity,
            &prev.version,
            &version,
        ));
        return;
    }
    let bare_package = (!rule.package.contains('@')).then(|| rule.package.clone());
    map.insert(
        identity.clone(),
        ActiveFreeze {
            identity,
            bare_package,
            version,
            reason: rule.reason.clone(),
            issue: rule.issue.clone(),
        },
    );
}

/// Find an active freeze rule matching `(dep_name, ver)` in either `name@major` or bare `name` form.
pub fn find_matching_freeze<'a>(
    freezes: &'a BTreeMap<String, ActiveFreeze>,
    dep_name: &str,
    ver: &Version,
) -> Option<&'a ActiveFreeze> {
    let id = package_identity(dep_name, ver);
    freezes.get(&id).or_else(|| {
        freezes
            .values()
            .find(|f| f.bare_package.as_deref() == Some(dep_name))
    })
}

/// Enforce `[[freeze]]`, `[workspace.freeze]`, and inline `freeze = true` pins across both
/// registry (`version`) and local `path` dependencies (`E053`).
pub fn enforce_manifest_freezes(
    base_dir: &Path,
    manifest: &Manifest,
    workspace_freezes: &[FreezeRule],
    file: &str,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let freezes = collect_freezes(manifest, workspace_freezes, file, &mut diags);
    if freezes.is_empty() {
        return diags;
    }
    let root_name = manifest
        .package
        .as_ref()
        .map_or("root", |p| p.name.as_str());
    let mut seen = BTreeSet::new();
    check_deps_against_freezes(
        base_dir,
        root_name,
        &manifest.dependencies,
        &freezes,
        file,
        &mut seen,
        &mut diags,
    );
    diags
}

fn parse_dep_req_version(raw: &str) -> Option<Version> {
    let clean = raw
        .trim()
        .trim_start_matches('^')
        .trim_start_matches(">=")
        .trim_start_matches('=');
    if let Ok(v) = Version::parse(clean) {
        return Some(v);
    }
    let parts: Vec<&str> = clean.split('.').collect();
    match parts.len() {
        1 => Version::parse(&format!("{clean}.0.0")).ok(),
        2 => Version::parse(&format!("{clean}.0")).ok(),
        _ => None,
    }
}

fn check_deps_against_freezes(
    base_dir: &Path,
    requester: &str,
    deps: &BTreeMap<String, crate::manifest::DepSpec>,
    freezes: &BTreeMap<String, ActiveFreeze>,
    file: &str,
    seen: &mut BTreeSet<PathBuf>,
    diags: &mut Vec<Diagnostic>,
) {
    for (alias, spec) in deps {
        let detailed = spec.detailed();
        let dep_name = detailed.package.as_deref().unwrap_or(alias.as_str());
        if let Some(ver_str) = &detailed.version
            && let Some(req_ver) = parse_dep_req_version(ver_str)
            && let Some(frz) = find_matching_freeze(freezes, dep_name, &req_ver)
            && req_ver != frz.version
        {
            diags.push(prpl_diag::resolution::incompatible_requirement(
                file,
                requester,
                dep_name,
                &req_ver,
                &frz.identity,
                &frz.version,
                &frz.reason,
            ));
        }
        let Some(rel_path) = &detailed.path else {
            continue;
        };
        let dep_dir = base_dir.join(rel_path);
        let canon = std::fs::canonicalize(&dep_dir).unwrap_or_else(|_| dep_dir.clone());
        if !seen.insert(canon) {
            continue;
        }
        let Ok(dep_manifest) = load_manifest(&dep_dir) else {
            continue;
        };
        let (pkg_name, pkg_ver_str) = match &dep_manifest.package {
            Some(pkg) => (pkg.name.as_str(), Some(pkg.version.as_str())),
            None => (dep_name, None),
        };
        if let Some(ver_str) = pkg_ver_str
            && let Ok(actual_ver) = Version::parse(ver_str)
            && let Some(frz) = find_matching_freeze(freezes, pkg_name, &actual_ver)
            && actual_ver != frz.version
        {
            diags.push(prpl_diag::resolution::incompatible_requirement(
                file,
                requester,
                pkg_name,
                &actual_ver,
                &frz.identity,
                &frz.version,
                &frz.reason,
            ));
        }
        check_deps_against_freezes(
            &dep_dir,
            pkg_name,
            &dep_manifest.dependencies,
            freezes,
            file,
            seen,
            diags,
        );
    }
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
        if let Some(frz) = find_matching_freeze(freezes, &dep_name, &req_ver)
            && req_ver > frz.version
        {
            diags.push(prpl_diag::resolution::incompatible_requirement(
                file,
                &requester,
                &dep_name,
                &req_ver,
                &frz.identity,
                &frz.version,
                &frz.reason,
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
                diags.push(prpl_diag::workspace::unavailable_version(
                    file,
                    1,
                    &dep_name,
                    &target_ver,
                    &requester,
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
            diags.push(prpl_diag::workspace::frozen_workspace_package(
                file, 1, id, &f.version, &fix_ver, &f.reason,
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

/// Expand workspace member paths and glob patterns deterministically (`PKG5`).
pub fn expand_workspace_members(
    root_dir: &Path,
    patterns: &[String],
    manifest_file: &str,
) -> Result<Vec<String>, Vec<Diagnostic>> {
    let canon_root = std::fs::canonicalize(root_dir).unwrap_or_else(|_| root_dir.to_path_buf());
    let mut expanded = BTreeSet::new();
    let mut diags = Vec::new();
    for pattern in patterns {
        if has_escape_component(pattern) {
            diags.push(prpl_diag::manifest::workspace_member_escape(
                manifest_file,
                pattern,
            ));
            continue;
        }
        let matches =
            match_member_pattern(root_dir, &canon_root, pattern, manifest_file, &mut diags);
        if matches.is_empty() && diags.is_empty() {
            diags.push(prpl_diag::manifest::unmatched_workspace_member(
                manifest_file,
                pattern,
            ));
        }
        expanded.extend(matches);
    }
    if !diags.is_empty() {
        return Err(diags);
    }
    Ok(expanded.into_iter().collect())
}

fn has_escape_component(pattern: &str) -> bool {
    use std::path::Component;
    Path::new(pattern).components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

fn match_member_pattern(
    root_dir: &Path,
    canon_root: &Path,
    pattern: &str,
    manifest_file: &str,
    diags: &mut Vec<Diagnostic>,
) -> Vec<String> {
    if let Some(prefix) = pattern.strip_suffix("/*") {
        return glob_member_children(root_dir, canon_root, prefix, pattern, manifest_file, diags);
    }
    if pattern == "*" {
        return glob_member_children(root_dir, canon_root, "", pattern, manifest_file, diags);
    }
    let dir = root_dir.join(pattern);
    if !dir.join(prpl_constants::MANIFEST_FILE).is_file() {
        diags.push(prpl_diag::manifest::unmatched_workspace_member(
            manifest_file,
            pattern,
        ));
        return Vec::new();
    }
    if let Ok(canon) = std::fs::canonicalize(&dir)
        && !canon.starts_with(canon_root)
    {
        diags.push(prpl_diag::manifest::workspace_member_escape(
            manifest_file,
            pattern,
        ));
        return Vec::new();
    }
    vec![pattern.to_owned()]
}

fn glob_member_children(
    root_dir: &Path,
    canon_root: &Path,
    prefix: &str,
    pattern: &str,
    manifest_file: &str,
    diags: &mut Vec<Diagnostic>,
) -> Vec<String> {
    let base = if prefix.is_empty() {
        root_dir.to_path_buf()
    } else {
        root_dir.join(prefix)
    };
    let Ok(entries) = std::fs::read_dir(&base) else {
        diags.push(prpl_diag::manifest::unmatched_workspace_member(
            manifest_file,
            pattern,
        ));
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join(prpl_constants::MANIFEST_FILE).is_file() {
            continue;
        }
        if let Ok(canon) = std::fs::canonicalize(&path)
            && !canon.starts_with(canon_root)
        {
            diags.push(prpl_diag::manifest::workspace_member_escape(
                manifest_file,
                pattern,
            ));
            continue;
        }
        let rel = if prefix.is_empty() {
            entry.file_name().to_string_lossy().into_owned()
        } else {
            format!("{prefix}/{}", entry.file_name().to_string_lossy())
        };
        found.push(rel);
    }
    found.sort();
    if found.is_empty() {
        diags.push(prpl_diag::manifest::unmatched_workspace_member(
            manifest_file,
            pattern,
        ));
    }
    found
}

fn validate_member_workspace_deps(
    member_file: &str,
    deps: &BTreeMap<String, crate::manifest::DepSpec>,
    ws_deps: &BTreeMap<String, crate::manifest::DepSpec>,
    member_names: &BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    for (alias, spec) in deps {
        let d = spec.detailed();
        if !d.workspace {
            continue;
        }
        if d.path.is_some() || d.git.is_some() || d.version.is_some() || d.registry.is_some() {
            diags.push(prpl_diag::manifest::conflicting_workspace_dep(
                member_file,
                alias,
            ));
            continue;
        }
        let target = d.package.as_deref().unwrap_or(alias.as_str());
        if !ws_deps.contains_key(target) && !member_names.contains(target) {
            diags.push(prpl_diag::manifest::unknown_workspace_dep(
                member_file,
                target,
            ));
        }
    }
}

/// Load a workspace from `root_dir` and enforce non-loosening policy inheritance (`S-PKG-22..25`).
pub fn load_workspace(root_dir: &Path) -> Result<LoadedWorkspace, Vec<Diagnostic>> {
    let root_manifest = load_manifest(root_dir).map_err(|d| vec![*d])?;
    let root_file = root_dir.join("pkg.toml").display().to_string();
    let Some(ws) = &root_manifest.workspace else {
        return Err(vec![prpl_diag::workspace::missing_workspace(root_file, 1)]);
    };

    let sorted_members = expand_workspace_members(root_dir, &ws.members, &root_file)?;
    let mut diags = Vec::new();
    let mut members = BTreeMap::new();
    let mut seen_names = BTreeSet::new();

    for rel in sorted_members {
        let dir = root_dir.join(&rel);
        match load_manifest(&dir) {
            Ok(m) => {
                let name = m
                    .package
                    .as_ref()
                    .map_or_else(|| rel.clone(), |p| p.name.clone());
                if !seen_names.insert(name.clone()) {
                    diags.push(prpl_diag::workspace::duplicate_workspace_member(
                        dir.join("pkg.toml").display().to_string(),
                        1,
                        &name,
                    ));
                    continue;
                }
                let level = m.package.as_ref().map_or(1, |pkg| pkg.level);
                let policy = m.compliance.resolve(level);
                let effective_compliance = match &ws.compliance {
                    Some(workspace) => {
                        merge_non_loosening_compliance(&workspace.resolve(2), &policy)
                    }
                    None => policy,
                };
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

    for member in members.values() {
        let mfile = member.dir.join("pkg.toml").display().to_string();
        validate_member_workspace_deps(
            &mfile,
            &member.manifest.dependencies,
            &ws.dependencies,
            &seen_names,
            &mut diags,
        );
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
