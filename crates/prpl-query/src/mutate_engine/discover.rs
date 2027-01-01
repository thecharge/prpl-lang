//! Git base-revision discovery, dirty crate selection, and cached Z3 link configuration.

use prpl_constants::graph::{RELEASE_BASE_TOML_REL, TOOL_GIT, TOOL_RUSTC, VENDORED_Z3_REL};
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::process::Command;

/// Resolve the git base revision from `scripts/release_base.toml` or `origin/main`.
pub fn resolve_base_rev(root: &Path) -> String {
    if let Ok(raw) = std::fs::read_to_string(root.join(RELEASE_BASE_TOML_REL))
        && let Ok(doc) = raw.parse::<toml::Value>()
        && let Some(commit) = doc.get("commit").and_then(|v| v.as_str())
        && !commit.is_empty()
    {
        return commit.to_string();
    }
    "origin/main".to_string()
}

/// List workspace crates modified between `base_rev` and `HEAD`.
///
/// Fails closed by falling back to all workspace crates under `crates/` when `git diff`
/// fails against a missing or shallow `base_rev` (never silently returning an empty set
/// for a populated workspace).
pub fn changed_crates_since(root: &Path, base_rev: &str) -> io::Result<Vec<String>> {
    let range = format!("{base_rev}..HEAD");
    let out = Command::new(TOOL_GIT)
        .args(["diff", "--name-only", &range, "--", "crates"])
        .current_dir(root)
        .output()?;
    if !out.status.success() {
        return list_all_workspace_crates(root);
    }
    let mut crates = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut parts = line.split('/');
        if let (Some("crates"), Some(name)) = (parts.next(), parts.next())
            && root.join("crates").join(name).join("Cargo.toml").is_file()
        {
            crates.insert(name.to_string());
        }
    }
    Ok(crates.into_iter().collect())
}

fn list_all_workspace_crates(root: &Path) -> io::Result<Vec<String>> {
    let crates_dir = root.join("crates");
    if !crates_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut crates = BTreeSet::new();
    for entry in std::fs::read_dir(&crates_dir)? {
        let entry = entry?;
        if entry.path().join("Cargo.toml").is_file()
            && let Some(name) = entry.file_name().to_str()
        {
            crates.insert(name.to_string());
        }
    }
    Ok(crates.into_iter().collect())
}

pub(super) fn cached_z3_cargo_configs(root: &Path) -> Option<(String, String)> {
    let z3_root = root.join(VENDORED_Z3_REL);
    let dir = std::fs::read_dir(z3_root)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.join("libz3.a").is_file())?;
    let host_out = Command::new(TOOL_RUSTC).arg("-vV").output().ok()?;
    let host = String::from_utf8_lossy(&host_out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: "))?
        .trim()
        .to_string();
    let search = format!(
        "target.{host}.z3.rustc-link-search=[\"native={}\"]",
        dir.display()
    );
    let libs = format!("target.{host}.z3.rustc-link-lib=[\"static=z3\",\"stdc++\"]");
    Some((search, libs))
}
