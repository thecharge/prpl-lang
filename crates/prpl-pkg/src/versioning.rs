//! Compiler-verified automatic semantic versioning (`prpl version`, `E051`),
//! exported API surface extraction & diffing, Conventional Commit parsing,
//! STE-compliant `CHANGELOG.md` generation, and git tagging.

use crate::loader::{LoadedPackage, canonical_type_sig};
use crate::manifest::{Capabilities, Manifest, MemoryContract};
use prpl_config::release::reason;
use prpl_syntax::ast::{Decorator, FnDecl, Item, LimitBound, Stmt, TypeExpr};
use semver::{Prerelease, Version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

/// `SemVer` bump magnitude ordered from weakest to strongest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BumpKind {
    /// No version change required.
    #[default]
    None,
    /// Backward-compatible internal fix (`0.0.+1`).
    Patch,
    /// Backward-compatible additive feature (`0.+1.0`).
    Minor,
    /// Breaking public API, capability, layout, or memory-contract change (`+1.0.0`, or `0.+1.0` pre-1.0).
    Major,
}

/// Extracted signature of one exported function.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedFnSig {
    /// Parameter count and `(is_mut, optional, canonical_type, limits)`.
    pub params: Vec<ParamSig>,
    /// Canonical return ok type (None for void).
    pub ret_ok: Option<String>,
    /// Canonical return error union variants (sorted).
    pub ret_errors: Vec<String>,
    /// Optional `@stage("...")` name for distributed RPC schema tracking.
    pub stage_name: Option<String>,
}

/// Extracted signature of one function parameter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParamSig {
    /// Whether parameter is `mut`.
    pub is_mut: bool,
    /// Whether parameter is optional or has a default value.
    pub optional_or_default: bool,
    /// Canonical base type signature.
    pub ty: String,
    /// Optional numeric range limit `(lo, hi)` for narrowing/widening checks.
    pub int_limits: Option<(Option<i64>, Option<i64>)>,
}

/// Extracted signature of one exported `type` or `enum`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedTypeSig {
    /// Canonical type or enum definition signature.
    pub repr: String,
    /// Layout decorators (`@pack`, `@align(...)`) preserved in order.
    pub layout_attrs: Vec<String>,
}

/// Complete compiler-extracted semantic surface of a package.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiSurface {
    /// Exported functions keyed by `name` (with sorted overloads).
    pub functions: BTreeMap<String, Vec<ExportedFnSig>>,
    /// Exported types and enums keyed by name.
    pub types: BTreeMap<String, ExportedTypeSig>,
    /// Exported constants (`export let`) keyed by name.
    pub constants: BTreeMap<String, String>,
    /// Package capability requirements.
    pub capabilities: Capabilities,
    /// Package memory contract.
    pub memory: MemoryContract,
}

impl ApiSurface {
    /// Deterministic SHA-256 hash of the canonical JSON API surface (`api_sha256`).
    pub fn api_sha256(&self) -> String {
        let json = serde_json::to_string(self).unwrap_or_default();
        let mut h = Sha256::new();
        h.update(json.as_bytes());
        let mut out = String::with_capacity(64);
        for b in h.finalize() {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
        }
        out
    }
}

/// Detailed result of diffing two `ApiSurface` snapshots.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceDiff {
    /// Compiler-proven minimum bump required.
    pub required_bump: BumpKind,
    /// Plain-English (<= 20 words each) breaking change explanations.
    pub breaking_reasons: Vec<String>,
    /// Plain-English additive change explanations.
    pub additive_reasons: Vec<String>,
}

/// Final computed version plan from `prpl version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionPlan {
    /// Previous `SemVer` version.
    pub current: String,
    /// Computed next `SemVer` version.
    pub next: String,
    /// Compiler-proven surface diff bump.
    pub surface_bump: BumpKind,
    /// Conventional commit bump.
    pub commit_bump: BumpKind,
    /// Winning bump (`max(surface_bump, commit_bump)`).
    pub final_bump: BumpKind,
    /// Human-readable plain-English change reasons (<= 20 words each).
    pub reasons: Vec<String>,
    /// Formatted git tag name (e.g. `"v1.2.0"`).
    pub tag: String,
}

/// Extract the canonical exported `ApiSurface` from a loaded package and manifest.
pub fn extract_api_surface(pkg: &LoadedPackage, manifest: &Manifest) -> ApiSurface {
    let mut surface = ApiSurface {
        capabilities: manifest.capabilities.clone(),
        memory: manifest.memory.clone(),
        ..ApiSurface::default()
    };

    for pf in &pkg.files {
        for item in &pf.program.items {
            if let Item::Export {
                decorators,
                item: inner,
                ..
            } = item
            {
                collect_exported_item(inner, decorators, &mut surface);
            }
        }
    }
    surface
}

fn collect_exported_item(item: &Item, outer_decs: &[Decorator], surface: &mut ApiSurface) {
    match item {
        Item::FnDecl(f) => {
            let sig = extract_fn_sig(f, outer_decs);
            surface
                .functions
                .entry(f.name.clone())
                .or_default()
                .push(sig);
        }
        Item::TypeDecl(t) => {
            let layout_attrs = extract_layout_attrs(outer_decs, &t.decorators);
            surface.types.insert(
                t.name.clone(),
                ExportedTypeSig {
                    repr: canonical_type_sig(&t.ty),
                    layout_attrs,
                },
            );
        }
        Item::EnumDecl(e) => {
            let layout_attrs = extract_layout_attrs(outer_decs, &e.decorators);
            let variants: Vec<String> = e
                .variants
                .iter()
                .map(|v| {
                    let fs: Vec<String> = v.fields.iter().map(canonical_type_sig).collect();
                    format!("{}({})", v.name, fs.join(","))
                })
                .collect();
            surface.types.insert(
                e.name.clone(),
                ExportedTypeSig {
                    repr: format!("enum{{{}}}", variants.join(";")),
                    layout_attrs,
                },
            );
        }
        Item::Stmt(Stmt::Let { pat, ty, .. }) => {
            let ty_str = ty
                .as_ref()
                .map_or_else(|| "inferred".to_owned(), canonical_type_sig);
            if let prpl_syntax::ast::Pattern::Ident(name) = pat {
                surface.constants.insert(name.clone(), ty_str);
            }
        }
        Item::Stmt(
            Stmt::Assign { .. }
            | Stmt::If { .. }
            | Stmt::Return { .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. }
            | Stmt::Expr { .. },
        )
        | Item::Use { .. }
        | Item::Export { .. }
        | Item::ExternDecl(_)
        | Item::TestDecl(_)
        | Item::ProveDecl(_) => {}
    }
}

fn extract_fn_sig(f: &FnDecl, outer_decs: &[Decorator]) -> ExportedFnSig {
    let params = f
        .params
        .iter()
        .map(|p| ParamSig {
            is_mut: p.is_mut,
            optional_or_default: p.optional || p.default.is_some(),
            ty: canonical_type_sig(&p.ty),
            int_limits: extract_int_limits(&p.ty),
        })
        .collect();
    let ret_ok = f.ret.as_ref().map(|r| canonical_type_sig(&r.ok_ty));
    let ret_errors = f
        .ret
        .as_ref()
        .and_then(|r| r.err_ty.as_ref())
        .map_or_else(Vec::new, split_union_variants);
    let stage_name = outer_decs
        .iter()
        .chain(&f.decorators)
        .find(|d| d.name == "stage")
        .map(|d| format!("{:?}", d.args));
    ExportedFnSig {
        params,
        ret_ok,
        ret_errors,
        stage_name,
    }
}

fn extract_int_limits(ty: &TypeExpr) -> Option<(Option<i64>, Option<i64>)> {
    if let TypeExpr::Limits { lo, hi, .. } = ty {
        let lo_v = match lo {
            Some(LimitBound::Int(v)) => Some(*v),
            _ => None,
        };
        let hi_v = match hi {
            Some(LimitBound::Int(v)) => Some(*v),
            _ => None,
        };
        return Some((lo_v, hi_v));
    }
    None
}

fn split_union_variants(ty: &TypeExpr) -> Vec<String> {
    let mut out = match ty {
        TypeExpr::Union(items) => items.iter().map(canonical_type_sig).collect(),
        other => vec![canonical_type_sig(other)],
    };
    out.sort();
    out.dedup();
    out
}

fn extract_layout_attrs(a: &[Decorator], b: &[Decorator]) -> Vec<String> {
    a.iter()
        .chain(b)
        .filter(|d| matches!(d.name.as_str(), "pack" | "align"))
        .map(|d| format!("@{}({:?})", d.name, d.args))
        .collect()
}

/// Diff two `ApiSurface` snapshots to compute the compiler-proven `SemVer` bump.
pub fn diff_api_surface(old: &ApiSurface, new: &ApiSurface) -> SurfaceDiff {
    let mut diff = SurfaceDiff {
        required_bump: BumpKind::Patch,
        ..SurfaceDiff::default()
    };

    diff_functions(old, new, &mut diff);
    diff_types_and_constants(old, new, &mut diff);
    diff_capabilities(&old.capabilities, &new.capabilities, &mut diff);
    diff_memory_contracts(&old.memory, &new.memory, &mut diff);

    if !diff.breaking_reasons.is_empty() {
        diff.required_bump = BumpKind::Major;
    } else if !diff.additive_reasons.is_empty() {
        diff.required_bump = BumpKind::Minor;
    }
    diff
}

fn diff_functions(old: &ApiSurface, new: &ApiSurface, diff: &mut SurfaceDiff) {
    for (name, old_overloads) in &old.functions {
        let Some(new_overloads) = new.functions.get(name) else {
            diff.breaking_reasons.push(reason::removed_function(name));
            continue;
        };
        if old_overloads.len() > new_overloads.len() {
            diff.breaking_reasons.push(reason::removed_overload(name));
            continue;
        }
        for (idx, ofn) in old_overloads.iter().enumerate() {
            let nfn = &new_overloads[idx];
            compare_fn_sigs(name, ofn, nfn, diff);
        }
        if new_overloads.len() > old_overloads.len() {
            diff.additive_reasons.push(reason::added_overload(name));
        }
    }
    for name in new.functions.keys() {
        if !old.functions.contains_key(name) {
            diff.additive_reasons.push(reason::added_function(name));
        }
    }
}

fn compare_fn_sigs(name: &str, old: &ExportedFnSig, new: &ExportedFnSig, diff: &mut SurfaceDiff) {
    if old.stage_name != new.stage_name {
        diff.breaking_reasons.push(reason::changed_stage(name));
    }
    if old.ret_ok != new.ret_ok {
        diff.breaking_reasons
            .push(reason::changed_return_type(name));
    }
    if new.ret_errors.iter().any(|e| !old.ret_errors.contains(e)) {
        diff.breaking_reasons.push(reason::widened_errors(name));
    } else if old.ret_errors.len() > new.ret_errors.len() {
        diff.additive_reasons.push(reason::narrowed_errors(name));
    }
    if new.params.len() < old.params.len() {
        diff.breaking_reasons.push(reason::removed_parameter(name));
        return;
    }
    for (op, np) in old.params.iter().zip(&new.params) {
        if op.ty != np.ty || op.is_mut != np.is_mut {
            diff.breaking_reasons
                .push(reason::changed_parameter_type(name));
        } else if limits_narrowed(op.int_limits, np.int_limits) {
            diff.breaking_reasons.push(reason::narrowed_limit(name));
        } else if limits_widened(op.int_limits, np.int_limits) {
            diff.additive_reasons.push(reason::widened_limit(name));
        }
    }
    for extra in &new.params[old.params.len()..] {
        if extra.optional_or_default {
            diff.additive_reasons
                .push(reason::added_optional_parameter(name));
        } else {
            diff.breaking_reasons
                .push(reason::added_required_parameter(name));
        }
    }
}

fn limits_narrowed(
    old: Option<(Option<i64>, Option<i64>)>,
    new: Option<(Option<i64>, Option<i64>)>,
) -> bool {
    let (Some((olo, ohi)), Some((nlo, nhi))) = (old, new) else {
        return old.is_none() && new.is_some();
    };
    let lo_tighter = match (olo, nlo) {
        (None, Some(_)) => true,
        (Some(o), Some(n)) => n > o,
        _ => false,
    };
    let hi_tighter = match (ohi, nhi) {
        (None, Some(_)) => true,
        (Some(o), Some(n)) => n < o,
        _ => false,
    };
    lo_tighter || hi_tighter
}

fn limits_widened(
    old: Option<(Option<i64>, Option<i64>)>,
    new: Option<(Option<i64>, Option<i64>)>,
) -> bool {
    if old == new || limits_narrowed(old, new) {
        return false;
    }
    old.is_some()
}

fn diff_types_and_constants(old: &ApiSurface, new: &ApiSurface, diff: &mut SurfaceDiff) {
    for (name, oty) in &old.types {
        match new.types.get(name) {
            None => diff.breaking_reasons.push(reason::removed_type(name)),
            Some(nty) if nty != oty => diff.breaking_reasons.push(reason::changed_type(name)),
            _ => {}
        }
    }
    for name in new.types.keys() {
        if !old.types.contains_key(name) {
            diff.additive_reasons.push(reason::added_type(name));
        }
    }
    for (name, oconst) in &old.constants {
        match new.constants.get(name) {
            None => diff.breaking_reasons.push(reason::removed_constant(name)),
            Some(nc) if nc != oconst => diff.breaking_reasons.push(reason::changed_constant(name)),
            _ => {}
        }
    }
    for name in new.constants.keys() {
        if !old.constants.contains_key(name) {
            diff.additive_reasons.push(reason::added_constant(name));
        }
    }
}

fn diff_capabilities(old: &Capabilities, new: &Capabilities, diff: &mut SurfaceDiff) {
    let fs_rank = |s: &str| match s {
        "write" => 2u8,
        "read" => 1,
        _ => 0,
    };
    if fs_rank(&new.fs) > fs_rank(&old.fs) {
        diff.breaking_reasons
            .push(reason::EXPANDED_FILESYSTEM.to_owned());
    }
    let checks = [
        ("net", old.net, new.net),
        ("exec", old.exec, new.exec),
        ("env", old.env, new.env),
        ("ffi", old.ffi, new.ffi),
        ("gpu", old.gpu, new.gpu),
        ("stage", old.stage, new.stage),
    ];
    for (cap, o, n) in checks {
        if n && !o {
            diff.breaking_reasons.push(reason::added_capability(cap));
        }
    }
}

fn diff_memory_contracts(old: &MemoryContract, new: &MemoryContract, diff: &mut SurfaceDiff) {
    for b in &old.supported {
        if !new.supported.contains(b) {
            diff.breaking_reasons.push(reason::removed_backend(b));
        }
    }
    for b in &new.supported {
        if !old.supported.contains(b) {
            diff.additive_reasons.push(reason::added_backend(b));
        }
    }
    if old.zero_storage_safe && !new.zero_storage_safe {
        diff.breaking_reasons
            .push(reason::WEAKENED_STORAGE.to_owned());
    }
    if old.spill_policy == "forbid" && new.spill_policy != "forbid" {
        diff.breaking_reasons
            .push(reason::WEAKENED_SPILL.to_owned());
    }
}

/// Compute minimum bump implied by Conventional Commit messages.
pub fn bump_from_commits(commits: &[String]) -> BumpKind {
    let mut bump = BumpKind::None;
    for msg in commits {
        let first = msg.lines().next().unwrap_or("").trim();
        if msg.contains("BREAKING CHANGE:") || first.contains("!:") {
            return BumpKind::Major;
        }
        if first.starts_with("feat:") || first.starts_with("feat(") {
            bump = bump.max(BumpKind::Minor);
        } else if first.starts_with("fix:")
            || first.starts_with("fix(")
            || first.starts_with("perf:")
            || first.starts_with("perf(")
        {
            bump = bump.max(BumpKind::Patch);
        }
    }
    bump
}

/// Parameters passed to [`compute_version_plan`].
#[derive(Debug, Clone)]
pub struct VersionRequest<'a> {
    /// Package name.
    pub pkg_name: &'a str,
    /// Current `SemVer` string from `pkg.toml`.
    pub current: &'a str,
    /// Tag template from `[release] tag_format`.
    pub tag_format: &'a str,
    /// Optional prerelease channel (`"alpha"`, `"beta"`, `"rc"`).
    pub pre_channel: Option<&'a str>,
    /// Optional explicit bump requested via `--set`.
    pub forced_bump: Option<BumpKind>,
    /// Manifest path for diagnostics.
    pub file: &'a str,
}

/// Compute the next `SemVer` version (`max(surface_diff, commits)`), blocking under-bumps (`E051`).
pub fn compute_version_plan(
    req: &VersionRequest<'_>,
    surface_diff: &SurfaceDiff,
    commits: &[String],
) -> crate::PkgResult<VersionPlan> {
    let current = Version::parse(req.current).map_err(|_| {
        Box::new(prpl_diag::version::current_version(
            req.file,
            1,
            req.current,
        ))
    })?;

    let commit_bump = bump_from_commits(commits);
    let min_bump = surface_diff.required_bump.max(commit_bump);
    let final_bump = if let Some(forced) = req.forced_bump {
        if forced < min_bump {
            let reason = surface_diff
                .breaking_reasons
                .first()
                .or_else(|| surface_diff.additive_reasons.first())
                .cloned()
                .unwrap_or_else(|| reason::HIGHER_BUMP.to_owned());
            return Err(Box::new(prpl_diag::version::insufficient_version_bump(
                req.file, 1, &forced, &min_bump, reason,
            )));
        }
        forced
    } else {
        min_bump
    };

    let prerelease = match req.pre_channel {
        Some(channel) => Prerelease::new(&format!("{channel}.1"))
            .map_err(|_| Box::new(prpl_diag::version::invalid_channel(req.file, channel)))?,
        None => Prerelease::EMPTY,
    };
    let next = advance_version(&current, final_bump, prerelease);
    let next_str = next.to_string();
    let tag = prpl_config::release::render_tag(req.tag_format, req.pkg_name, &next_str);

    let mut reasons = surface_diff.breaking_reasons.clone();
    reasons.extend(surface_diff.additive_reasons.clone());
    if reasons.is_empty() {
        reasons.push(reason::INTERNAL_FIXES.to_owned());
    }

    Ok(VersionPlan {
        current: req.current.to_owned(),
        next: next_str,
        surface_bump: surface_diff.required_bump,
        commit_bump,
        final_bump,
        reasons,
        tag,
    })
}

fn advance_version(cur: &Version, bump: BumpKind, pre: Prerelease) -> Version {
    let mut next = cur.clone();
    match bump {
        BumpKind::Major => {
            if cur.major == 0 {
                next.minor += 1;
                next.patch = 0;
            } else {
                next.major += 1;
                next.minor = 0;
                next.patch = 0;
            }
        }
        BumpKind::Minor => {
            next.minor += 1;
            next.patch = 0;
        }
        BumpKind::Patch | BumpKind::None => {
            next.patch += 1;
        }
    }
    next.pre = pre;
    next.build = semver::BuildMetadata::EMPTY;
    next
}

/// Render a deterministic ASD-STE100 / ISO 24495-1 `CHANGELOG.md` entry (<= 20 words/sentence).
pub fn render_changelog_entry(plan: &VersionPlan) -> String {
    prpl_config::release::changelog_entry(&plan.tag, &plan.reasons)
}

/// Apply `VersionPlan` to `repo_dir`: update `pkg.toml`, prepend `CHANGELOG.md`,
/// and optionally create a git tag (`sign_tags = false` for unsigned test repos).
pub fn apply_version_plan(
    repo_dir: &Path,
    plan: &VersionPlan,
    changelog_rel: &str,
    create_tag: bool,
    sign_tag: bool,
) -> crate::PkgResult<()> {
    let manifest_path = repo_dir.join(prpl_constants::MANIFEST_FILE);
    let raw = fs::read_to_string(&manifest_path).map_err(|_| {
        Box::new(prpl_diag::version::read_version_manifest(
            manifest_path.display().to_string(),
            1,
        ))
    })?;
    let updated = prpl_config::manifest::update_package_version(raw, &plan.current, &plan.next)
        .ok_or_else(|| {
            Box::new(prpl_diag::version::version_plan_mismatch(
                manifest_path.display().to_string(),
                &plan.current,
            ))
        })?;
    let cl_path = repo_dir.join(changelog_rel);
    let existing = match fs::read_to_string(&cl_path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => {
            return Err(Box::new(prpl_diag::version::read_changelog(
                cl_path.display().to_string(),
            )));
        }
    };
    fs::write(&manifest_path, updated).map_err(|_| {
        Box::new(prpl_diag::version::write_version_manifest(
            manifest_path.display().to_string(),
            1,
        ))
    })?;

    let entry = render_changelog_entry(plan);
    if let Some(changelog) = prpl_config::release::prepend_entry(&existing, &entry) {
        fs::write(&cl_path, changelog)
            .map_err(|_| prpl_diag::version::write_changelog(cl_path.display().to_string(), 1))?;
    }

    if create_tag {
        let mut args = vec!["tag"];
        if sign_tag {
            args.push("-s");
        } else {
            args.push("-a");
        }
        args.push(&plan.tag);
        args.push("-m");
        args.push(&plan.tag);
        let status = Command::new("git")
            .current_dir(repo_dir)
            .args(&args)
            .status()
            .map_err(|_| Box::new(prpl_diag::version::tag_invocation("pkg.toml", 1)))?;
        if !status.success() {
            return Err(Box::new(prpl_diag::version::tag_failure(
                "pkg.toml", 1, &plan.tag,
            )));
        }
    }
    Ok(())
}
