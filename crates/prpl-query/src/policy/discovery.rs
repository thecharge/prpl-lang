//! 4-tier off-codebase TOML policy pack parser and deterministic discovery.

use super::schema::{POLICY_SCHEMA_VERSION, PkgPolicySection, PolicyDiscoveryConfig, PolicyPack};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Ordered policy packs resolved across all 4 off-codebase tiers.
#[derive(Debug, Clone, Default)]
pub struct DiscoveredPacks {
    /// Base packs from Tiers 1-3 (`root_policy_dir`, `policy_dir`, `pkg.toml [policy].dir`).
    pub base_packs: Vec<PolicyPack>,
    /// Overlay packs from Tier 3 (`pkg.toml [policy].overlays`) and Tier 4 (`--policy-overlay`).
    pub overlay_packs: Vec<PolicyPack>,
    /// Optional baseline file configured in `pkg.toml [policy].baseline_file`.
    pub baseline_file: Option<PathBuf>,
    /// Whether `pkg.toml [policy].strict_ratchet` was enabled.
    pub strict_ratchet: bool,
}

/// Parse and validate a TOML policy pack from raw text.
pub fn parse_policy_pack_str(
    src: &str,
    source_path: Option<PathBuf>,
) -> Result<PolicyPack, String> {
    let mut hasher = Sha256::new();
    hasher.update(src.as_bytes());
    let digest = format!("{:x}", hasher.finalize());

    let mut pack: PolicyPack = toml::from_str(src).map_err(|err| {
        let label = source_path
            .as_ref()
            .map_or_else(|| "<inline>".to_owned(), |p| p.display().to_string());
        format!("failed to parse policy pack '{label}': {err}")
    })?;
    if pack.pack.schema_version != POLICY_SCHEMA_VERSION {
        let msg = format!(
            "policy pack '{}' has unsupported schema_version {} (expected {POLICY_SCHEMA_VERSION})",
            pack.pack.pack_id, pack.pack.schema_version
        );
        return Err(msg);
    }
    if let Some(expected) = &pack.pack.sha256
        && !expected.eq_ignore_ascii_case(&digest)
    {
        let msg = format!(
            "policy pack '{}' sha256 mismatch: expected {}, got {}",
            pack.pack.pack_id, expected, digest
        );
        return Err(msg);
    }
    let mut seen_ids = BTreeSet::new();
    for rule in &pack.policy {
        if !seen_ids.insert(rule.id.as_str()) {
            let msg = format!(
                "duplicate policy id '{}' inside pack '{}'",
                rule.id, pack.pack.pack_id
            );
            return Err(msg);
        }
    }
    pack.source_path = source_path;
    pack.content_sha256 = digest;
    Ok(pack)
}

/// Parse and validate a TOML policy pack file from disk.
pub fn parse_policy_pack_file(path: &Path) -> Result<PolicyPack, String> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) => {
            let msg = format!("failed to read policy pack '{}': {err}", path.display());
            return Err(msg);
        }
    };
    parse_policy_pack_str(&raw, Some(path.to_path_buf()))
}

/// Discover policy packs across all 4 off-codebase tiers in deterministic sorted order.
pub fn discover_policy_packs(cfg: &PolicyDiscoveryConfig) -> Result<DiscoveredPacks, String> {
    let mut out = DiscoveredPacks::default();
    load_base_tier_packs(cfg, &mut out.base_packs)?;
    if let Some(section) = load_pkg_policy_section(&cfg.project_root)? {
        apply_pkg_policy_section(&cfg.project_root, section, &mut out)?;
    }
    for ov in &cfg.overlays {
        let resolved = resolve_rel(&cfg.project_root, ov);
        out.overlay_packs.push(parse_policy_pack_file(&resolved)?);
    }
    Ok(out)
}

fn load_base_tier_packs(
    cfg: &PolicyDiscoveryConfig,
    dest: &mut Vec<PolicyPack>,
) -> Result<(), String> {
    if let Some(root_dir) = &cfg.root_policy_dir {
        load_dir_packs(root_dir, dest, false)?;
    } else if cfg.policy_dir.is_none() {
        let default_dir = cfg.project_root.join("policies");
        if default_dir.is_dir() {
            load_dir_packs(&default_dir, dest, true)?;
        }
    }
    if let Some(ext_dir) = &cfg.policy_dir {
        load_dir_packs(ext_dir, dest, true)?;
    }
    Ok(())
}

fn apply_pkg_policy_section(
    project_root: &Path,
    section: PkgPolicySection,
    out: &mut DiscoveredPacks,
) -> Result<(), String> {
    if let Some(dir) = section.dir {
        let resolved = resolve_rel(project_root, Path::new(&dir));
        load_dir_packs(&resolved, &mut out.base_packs, true)?;
    }
    for ov in section.overlays {
        let resolved = resolve_rel(project_root, Path::new(&ov));
        out.overlay_packs.push(parse_policy_pack_file(&resolved)?);
    }
    if let Some(bf) = section.baseline_file {
        out.baseline_file = Some(resolve_rel(project_root, Path::new(&bf)));
    }
    out.strict_ratchet = section.strict_ratchet.unwrap_or(false);
    Ok(())
}

fn resolve_rel(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

fn load_dir_packs(
    dir: &Path,
    dest: &mut Vec<PolicyPack>,
    skip_example_overlays: bool,
) -> Result<(), String> {
    if !dir.is_dir() {
        let msg = format!(
            "policy directory '{}' does not exist or is not a directory",
            dir.display()
        );
        return Err(msg);
    }
    let mut files = BTreeSet::new();
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(err) => {
            let msg = format!("failed to read policy directory '{}': {err}", dir.display());
            return Err(msg);
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("toml") {
            let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if skip_example_overlays && fname.contains("overlay") {
                continue;
            }
            files.insert(path);
        }
    }
    for file in files {
        dest.push(parse_policy_pack_file(&file)?);
    }
    Ok(())
}

fn load_pkg_policy_section(project_root: &Path) -> Result<Option<PkgPolicySection>, String> {
    let manifest = project_root.join("pkg.toml");
    if !manifest.is_file() {
        return Ok(None);
    }
    let raw = match fs::read_to_string(&manifest) {
        Ok(s) => s,
        Err(err) => {
            let msg = format!("failed to read '{}': {err}", manifest.display());
            return Err(msg);
        }
    };
    let val: toml::Value = match toml::from_str(&raw) {
        Ok(v) => v,
        Err(err) => {
            let msg = format!("failed to parse '{}': {err}", manifest.display());
            return Err(msg);
        }
    };
    let Some(policy_val) = val.get("policy") else {
        return Ok(None);
    };
    let section: PkgPolicySection = match policy_val.clone().try_into() {
        Ok(s) => s,
        Err(err) => {
            let msg = format!(
                "invalid [policy] section in '{}': {err}",
                manifest.display()
            );
            return Err(msg);
        }
    };
    Ok(Some(section))
}
