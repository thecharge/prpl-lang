//! Resolve host build tools before spawning them or their subprocesses.

use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

fn project_root(cwd: &Path) -> &Path {
    cwd.ancestors()
        .find(|dir| dir.join("pkg.toml").is_file())
        .unwrap_or(cwd)
}

fn executable(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    meta.is_file()
}

/// Search absolute host PATH entries outside the current PRPL package.
/// The selected compiler receives the same search path for its own tools.
pub fn command(name: &'static str) -> io::Result<Command> {
    let cwd = env::current_dir()?.canonicalize()?;
    let project = project_root(&cwd);
    let in_project = |path: &Path| project.parent().is_some() && path.starts_with(project);
    let path = env::var_os(prpl_constants::env::PATH).unwrap_or_default();
    let dirs: Vec<PathBuf> = env::split_paths(&path)
        .filter(|dir| dir.is_absolute() && !in_project(dir))
        .filter_map(|dir| dir.canonicalize().ok())
        .filter(|dir| !in_project(dir) && dir.is_dir())
        .collect();
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    let selected = dirs
        .iter()
        .filter_map(|dir| dir.join(&file).canonicalize().ok())
        .find(|path| !in_project(path) && executable(path))
        .ok_or(io::ErrorKind::NotFound)?;
    let mut child = Command::new(selected);
    let path = env::join_paths(dirs).map_err(io::Error::other)?;
    child.env(prpl_constants::env::PATH, path);
    Ok(child)
}
