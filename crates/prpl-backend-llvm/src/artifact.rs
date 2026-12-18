//! Keep compiler intermediates private and install verified outputs atomically.
use prpl_backend_c11::cas_cache::output_directory;
use std::path::Path;
use tempfile::TempDir;

pub(super) fn scratch(parent: &Path) -> Result<TempDir, String> {
    tempfile::tempdir_in(parent)
        .map_err(|error| format!(prpl_diag::error_text!(stage_llvm_output), error))
}

pub(super) fn build<T>(
    dest: &Path,
    compile: impl FnOnce(&Path, &Path) -> Result<T, String>,
) -> Result<T, String> {
    let dir = scratch(output_directory(dest))?;
    let source = dir.path().join("input.c");
    let output = dir.path().join("program");
    let report = compile(&source, &output)?;
    std::fs::rename(output, dest)
        .map_err(|error| format!(prpl_diag::error_text!(install_llvm_output), error))?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::parse_wasm_imports;
    use std::fs;

    #[test]
    fn invalid_module_cannot_replace_the_previous_artifact() {
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("app.wasm");
        fs::write(&dest, b"previous").unwrap();
        let compile = |bytes: &[u8]| {
            build(&dest, |_, output| {
                fs::write(output, bytes).unwrap();
                parse_wasm_imports(&fs::read(output).unwrap())
            })
        };
        assert!(compile(b"\0asm\x01\0\0\0\x02").is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"previous");
        let valid = b"\0asm\x01\0\0\0";
        assert!(compile(valid).unwrap().is_empty());
        assert_eq!(fs::read(&dest).unwrap(), valid);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
