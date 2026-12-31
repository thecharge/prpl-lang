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

/// Strip the Windows verbatim path prefix (`\\?\`) from canonicalized drive or
/// UNC paths so MinGW tools like `gcc.exe` can resolve relative `../libexec`
/// helpers without requiring `zig`. Non-verbatim paths pass through unchanged.
pub fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{unc}"));
    }
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        let bytes = stripped.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return PathBuf::from(stripped);
        }
    }
    path.to_path_buf()
}

/// Search absolute host PATH entries outside the current PRPL package.
/// The selected compiler receives the same search path for its own tools.
pub fn command(name: &'static str) -> io::Result<Command> {
    let cwd = strip_windows_verbatim_prefix(&env::current_dir()?.canonicalize()?);
    let project = project_root(&cwd);
    let in_project = |path: &Path| project.parent().is_some() && path.starts_with(project);
    let path = env::var_os(prpl_constants::env::PATH).unwrap_or_default();
    let dirs: Vec<PathBuf> = env::split_paths(&path)
        .filter(|dir| dir.is_absolute() && !in_project(dir))
        .filter_map(|dir| dir.canonicalize().ok())
        .map(|dir| strip_windows_verbatim_prefix(&dir))
        .filter(|dir| !in_project(dir) && dir.is_dir())
        .collect();
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    let selected = dirs
        .iter()
        .filter_map(|dir| dir.join(&file).canonicalize().ok())
        .map(|path| strip_windows_verbatim_prefix(&path))
        .find(|path| !in_project(path) && executable(path))
        .ok_or(io::ErrorKind::NotFound)?;
    let mut child = Command::new(selected);
    let path = env::join_paths(dirs).map_err(io::Error::other)?;
    child.env(prpl_constants::env::PATH, path);
    Ok(child)
}

#[cfg(test)]
mod tests {
    use super::strip_windows_verbatim_prefix;
    use std::path::{Path, PathBuf};

    #[test]
    fn strips_windows_verbatim_drive_and_unc_prefixes() {
        assert_eq!(
            strip_windows_verbatim_prefix(Path::new(r"\\?\C:\msys64\mingw64\bin\gcc.exe")),
            PathBuf::from(r"C:\msys64\mingw64\bin\gcc.exe")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(Path::new(r"\\?\UNC\server\share\bin\gcc.exe")),
            PathBuf::from(r"\\server\share\bin\gcc.exe")
        );
    }

    #[test]
    fn preserves_non_verbatim_and_volume_paths() {
        for raw in [
            r"C:\msys64\mingw64\bin\gcc.exe",
            "/usr/bin/gcc",
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\bin",
        ] {
            assert_eq!(
                strip_windows_verbatim_prefix(Path::new(raw)),
                PathBuf::from(raw)
            );
        }
    }
}
