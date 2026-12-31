//! Embed a deterministic 8-character lowercase hex Git commit SHA in `prpl --version`.

use std::path::Path;
use std::process::Command;

fn normalize_short_sha(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() < 8 {
        return None;
    }
    let prefix = &trimmed[..8];
    if prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(prefix.to_ascii_lowercase())
    } else {
        None
    }
}

fn emit_git_rerun_hints(repo_root: &Path) {
    let head = repo_root.join(".git").join("HEAD");
    if !head.is_file() {
        return;
    }
    println!("cargo:rerun-if-changed={}", head.display());
    if let Ok(contents) = std::fs::read_to_string(&head)
        && let Some(ref_path) = contents.trim().strip_prefix("ref:")
    {
        let target = repo_root.join(".git").join(ref_path.trim());
        if target.is_file() {
            println!("cargo:rerun-if-changed={}", target.display());
        }
    }
}

fn git_short_sha(repo_root: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--short=8", "HEAD"])
        .current_dir(repo_root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    normalize_short_sha(&text)
}

fn main() {
    println!(
        "cargo:rerun-if-env-changed={}",
        prpl_constants::env::GIT_SHA
    );
    let manifest_dir =
        std::env::var(prpl_constants::env::CARGO_MANIFEST_DIR).unwrap_or_else(|_| ".".to_owned());
    let repo_root = Path::new(&manifest_dir)
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new(&manifest_dir));
    emit_git_rerun_hints(repo_root);
    let sha = std::env::var(prpl_constants::env::GIT_SHA)
        .ok()
        .and_then(|v| normalize_short_sha(&v))
        .or_else(|| git_short_sha(repo_root))
        .unwrap_or_else(|| "00000000".to_owned());
    println!("cargo:rustc-env=PRPL_GIT_SHORT_SHA={sha}");
}
