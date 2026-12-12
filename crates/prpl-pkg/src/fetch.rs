//! Deterministic dependency source fetchers for local `path`, private/public
//! `[registries]`, and `git` (`branch`/`tag`/`rev`/`release` + monorepo `subdir`)
//! pinned to exact commit SHA, `tree_sha256`, and `artifact_sha256`.

use crate::manifest::DetailedDep;
use prpl_diag::Diagnostic;
use semver::Version;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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
        return Err(Box::new(Diagnostic::error(
            "E033",
            dir.display().to_string(),
            1,
            "package directory not found for hashing",
            "The expected dependency directory does not exist.",
            "Run prpl lock to refresh dependency trees.",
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
            Box::new(Diagnostic::error(
                "E033",
                rel.clone(),
                1,
                "cannot read package file for hashing",
                "Failed to read a file while verifying tree_sha256.",
                "Check file permissions in the dependency cache.",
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
        if path.is_dir() {
            collect_files_recursive(root, &path, acc);
        } else if path.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            acc.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Fetch a dependency from `path`, local/mock `[registries]`, or `git` (`branch`/`tag`/`rev`/`release` + `subdir`).
pub fn fetch_dependency(
    name: &str,
    spec: &DetailedDep,
    base_dir: &Path,
    registries: &BTreeMap<String, String>,
    cache_dir: &Path,
) -> crate::PkgResult<FetchedDep> {
    if let Some(rel_path) = &spec.path {
        let resolved = base_dir.join(rel_path);
        let tree_sha256 = hash_tree_sha256(&resolved)?;
        return Ok(FetchedDep {
            root_dir: resolved,
            source: FetchedSource::Path {
                path: rel_path.clone(),
            },
            artifact_sha256: tree_sha256.clone(),
            tree_sha256,
        });
    }

    if let Some(git_url) = &spec.git {
        return fetch_git_dep(name, git_url, spec, cache_dir);
    }

    if let Some(ver) = &spec.version {
        let reg_name = spec.registry.as_deref().unwrap_or("default");
        let reg_root = registries.get(reg_name).ok_or_else(|| {
            Box::new(Diagnostic::error(
                "E050",
                "pkg.toml",
                1,
                format!("unknown registry '{reg_name}' for '{name}'"),
                "This registry name is not configured under [registries].",
                format!("Add {reg_name} = \"...\" under [registries] in pkg.toml."),
            ))
        })?;
        let pkg_dir = Path::new(reg_root).join(name).join(ver);
        let tree_sha256 = hash_tree_sha256(&pkg_dir)?;
        let artifact_sha256 = compute_registry_artifact_hash(&pkg_dir, &tree_sha256);
        return Ok(FetchedDep {
            root_dir: pkg_dir,
            source: FetchedSource::Registry {
                registry: reg_root.clone(),
                version: ver.clone(),
            },
            tree_sha256,
            artifact_sha256,
        });
    }

    Err(Box::new(Diagnostic::error(
        "E050",
        "pkg.toml",
        1,
        format!("dependency '{name}' has no source"),
        "A dependency must set version, path, or git.",
        "Specify version, path, or git for this dependency.",
    )))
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
    if name.is_empty()
        || name.starts_with('-')
        || name.contains("..")
        || name.contains('/')
        || name.contains('\\')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(Box::new(Diagnostic::error(
            "E033",
            "pkg.toml",
            1,
            format!("invalid dependency name '{name}'"),
            "Dependency names cannot contain path traversal or option flags.",
            "Use letters, digits, underscores, dots, or internal hyphens.",
        )));
    }
    Ok(())
}

fn validate_safe_git_arg(val: &str, label: &str) -> crate::PkgResult<()> {
    if val.is_empty() || val.starts_with('-') || val.chars().any(char::is_control) {
        return Err(Box::new(Diagnostic::error(
            "E033",
            "pkg.toml",
            1,
            format!("unsafe git {label} '{val}'"),
            "Git URLs and refs cannot start with '-' or contain control characters.",
            "Provide a valid repository URL, branch, tag, or commit hash.",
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
        return Err(Box::new(Diagnostic::error(
            "E033",
            "pkg.toml",
            1,
            format!("unsafe git subdir '{sub}'"),
            "Subdir paths cannot escape the checked-out repository.",
            "Use a relative path inside the repository without '..'.",
        )));
    }
    let joined = checkout_dir.join(sub_p);
    if let (Ok(base), Ok(target)) = (fs::canonicalize(checkout_dir), fs::canonicalize(&joined))
        && !target.starts_with(&base)
    {
        return Err(Box::new(Diagnostic::error(
            "E033",
            "pkg.toml",
            1,
            format!("git subdir '{sub}' escapes checkout"),
            "Symlink or path traversal left the dependency checkout.",
            "Use a clean relative directory inside the repository.",
        )));
    }
    Ok(joined)
}

fn fetch_git_dep(
    name: &str,
    git_url: &str,
    spec: &DetailedDep,
    cache_dir: &Path,
) -> crate::PkgResult<FetchedDep> {
    validate_safe_dep_name(name)?;
    validate_safe_git_arg(git_url, "url")?;
    let checkout_dir = cache_dir.join(format!("git_{name}"));
    if checkout_dir.exists() {
        let _ = fs::remove_dir_all(&checkout_dir);
    }
    fs::create_dir_all(cache_dir).map_err(|_| {
        Box::new(Diagnostic::error(
            "E033",
            "pkg.toml",
            1,
            "cannot create dependency cache directory",
            "Failed to create local cache directory for git checkout.",
            "Check write permissions for the cache directory.",
        ))
    })?;

    run_git(
        cache_dir,
        &[
            "clone",
            "--quiet",
            "--",
            git_url,
            checkout_dir.to_str().unwrap_or(""),
        ],
        name,
    )?;

    let target_ref = resolve_git_target_ref(&checkout_dir, spec, name)?;
    validate_safe_git_arg(&target_ref, "ref")?;
    run_git(
        &checkout_dir,
        &["checkout", "--quiet", &target_ref, "--"],
        name,
    )?;

    let commit = run_git(&checkout_dir, &["rev-parse", "HEAD"], name)?;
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
            git: git_url.to_owned(),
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
        return resolve_git_release_tag(repo_dir, rel, name);
    }
    Ok("HEAD".to_owned())
}

fn resolve_git_release_tag(
    repo_dir: &Path,
    selector: &str,
    name: &str,
) -> crate::PkgResult<String> {
    if selector != "latest-stable" && selector != "rc" {
        return Ok(selector.to_owned());
    }
    let tags_raw = run_git(repo_dir, &["tag", "--list"], name)?;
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
        Box::new(Diagnostic::error(
            "E050",
            "pkg.toml",
            1,
            format!("no git tag matches release '{selector}' for '{name}'"),
            "The git repository has no matching SemVer release tag.",
            "Publish a SemVer tag like v1.0.0 or pin tag/rev explicitly.",
        ))
    })
}

fn run_git(cwd: &Path, args: &[&str], dep_name: &str) -> crate::PkgResult<String> {
    let out = Command::new("git")
        .current_dir(cwd)
        .args(args)
        .output()
        .map_err(|_| {
            Box::new(Diagnostic::error(
                "E033",
                "pkg.toml",
                1,
                format!("failed to invoke git for '{dep_name}'"),
                "The git executable could not be started.",
                "Install git or use a local path dependency.",
            ))
        })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(Box::new(Diagnostic::error(
            "E033",
            "pkg.toml",
            1,
            format!("git command failed for '{dep_name}'"),
            format!("git {} failed: {stderr}", args.join(" ")),
            "Verify the repository URL, branch, tag, or commit hash.",
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}
