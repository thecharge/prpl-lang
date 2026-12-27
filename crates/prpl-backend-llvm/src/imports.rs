//! Check the full core module before using any import as capability evidence.
use wasmparser::{Parser, Payload, Validator};

/// Adapt only after auditing the program's core imports. Keep the command adapter
/// in the compiler so the result cannot depend on tools installed on the host.
pub(super) fn command_component(core: &[u8]) -> Result<Vec<u8>, String> {
    use wasi_preview1_component_adapter_provider::{
        WASI_SNAPSHOT_PREVIEW1_ADAPTER_NAME, WASI_SNAPSHOT_PREVIEW1_COMMAND_ADAPTER,
    };
    wit_component::ComponentEncoder::default()
        .validate(true)
        .module(core)
        .and_then(|encoder| {
            encoder.adapter(
                WASI_SNAPSHOT_PREVIEW1_ADAPTER_NAME,
                WASI_SNAPSHOT_PREVIEW1_COMMAND_ADAPTER,
            )
        })
        .and_then(|mut encoder| encoder.encode())
        .map_err(|error| format!(prpl_diag::error_text!(llvm_wasm_compile), error))
}

/// Return ordered module and field names, or reject the entire artifact.
pub fn parse_wasm_imports(bytes: &[u8]) -> Result<Vec<String>, String> {
    let invalid = prpl_diag::error_text!(invalid_wasm_binary);
    if !Parser::is_core_wasm(bytes) {
        return Err(invalid.to_owned());
    }
    Validator::new()
        .validate_all(bytes)
        .map_err(|_| invalid.to_owned())?;
    let mut names = Vec::new();
    for payload in Parser::new(0).parse_all(bytes) {
        if let Payload::ImportSection(imports) = payload.map_err(|_| invalid.to_owned())? {
            for entry in imports {
                let import = entry.map_err(|_| invalid.to_owned())?;
                if import.module.contains(':') || import.name.contains(':') {
                    return Err(invalid.to_owned());
                }
                names.push(format!("{}::{}", import.module, import.name));
            }
        }
    }
    Ok(names)
}
