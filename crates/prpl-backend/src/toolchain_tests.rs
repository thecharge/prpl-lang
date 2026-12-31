use super::strip_windows_verbatim_prefix;
use std::path::{Path, PathBuf};

#[test]
fn strips_windows_verbatim_drive_and_unc_prefixes() {
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\C:\msys64\mingw64\bin\gcc.exe")),
        PathBuf::from(r"C:\msys64\mingw64\bin\gcc.exe")
    );
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\C:")),
        PathBuf::from("C:")
    );
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\UNC\server\share\bin\gcc.exe")),
        PathBuf::from(r"\\server\share\bin\gcc.exe")
    );
}

#[test]
fn preserves_non_verbatim_and_invalid_verbatim_drive_paths() {
    for raw in [
        r"C:\msys64\mingw64\bin\gcc.exe",
        "/usr/bin/gcc",
        r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\bin",
        r"\\?\1:\bin\gcc.exe",
        r"\\?\C\bin\gcc.exe",
        r"\\?\C",
    ] {
        assert_eq!(
            strip_windows_verbatim_prefix(Path::new(raw)),
            PathBuf::from(raw)
        );
    }
}

#[cfg(unix)]
#[test]
fn preserves_non_utf8_paths_unchanged() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let raw = Path::new(OsStr::from_bytes(b"/tmp/prpl-\xff/gcc"));
    assert_eq!(strip_windows_verbatim_prefix(raw), raw.to_path_buf());
}
