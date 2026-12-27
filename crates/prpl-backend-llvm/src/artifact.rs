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

    #[test]
    fn component_errors_preserve_the_last_command_and_allow_recovery() {
        use crate::{WasmTarget, wasm_report};
        let root = tempfile::tempdir().unwrap();
        let dest = root.path().join("app.wasm");
        fs::write(&dest, b"previous").unwrap();
        // One no-op _start and one page of exported memory, without imports.
        let core = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x05\x03\x01\0\x01\x07\x13\x02\x06memory\x02\0\x06_start\0\0\x0a\x04\x01\x02\0\x0b";
        assert!(parse_wasm_imports(core).unwrap().is_empty());
        let install = |source: &[u8], blocked: bool| {
            build(&dest, |_, output| {
                if blocked {
                    fs::create_dir(output).unwrap();
                } else {
                    fs::write(output, source).unwrap();
                }
                wasm_report(
                    WasmTarget::WasiP2,
                    output,
                    source.to_vec(),
                    Vec::new(),
                    Vec::new(),
                )
            })
        };
        let invalid = install(b"invalid core", false).unwrap_err();
        assert!(
            invalid.starts_with("LLVM wasm compile failed:"),
            "{invalid}"
        );
        assert_eq!(fs::read(&dest).unwrap(), b"previous");
        let denied = install(core, true).unwrap_err();
        assert!(
            denied.starts_with("Cannot install compiler output:"),
            "{denied}"
        );
        assert_eq!(fs::read(&dest).unwrap(), b"previous");
        let report = install(core, false).unwrap();
        let saved = fs::read(&dest).unwrap();
        assert!(wasmparser::Parser::is_component(&saved));
        wasmparser::Validator::new().validate_all(&saved).unwrap();
        assert_eq!(report.wasm_bytes, saved.len());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
