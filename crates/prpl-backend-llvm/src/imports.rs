//! Check the full core module before using any import as capability evidence.
use wasmparser::{Parser, Payload, Validator};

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
