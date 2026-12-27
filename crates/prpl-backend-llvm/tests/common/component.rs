//! Check the outer command independently before replaying its core on Node Preview 1.
use wasmparser::{Parser, Payload, Validator};

pub(super) fn command_core(bytes: &[u8]) -> &[u8] {
    assert!(
        Parser::is_component(bytes),
        "expected a Preview 2 component"
    );
    Validator::new()
        .validate_all(bytes)
        .expect("component validation");
    let mut depth = 0;
    let mut has_command = false;
    let mut core = None;
    for payload in Parser::new(0).parse_all(bytes) {
        match payload.unwrap() {
            Payload::Version { .. } => depth += 1,
            Payload::End(_) => depth -= 1,
            Payload::ComponentExportSection(exports) if depth == 1 => {
                for export in exports {
                    let name = export.unwrap().name.0;
                    has_command |= name.starts_with("wasi:cli/run@0.2.");
                }
            }
            Payload::ModuleSection {
                unchecked_range, ..
            } if depth == 1 => {
                let module = &bytes[unchecked_range];
                if exports_start(module) {
                    assert!(core.replace(module).is_none(), "multiple command modules");
                }
            }
            _ => {}
        }
    }
    assert!(has_command, "missing wasi:cli/run");
    core.expect("missing Preview 1 command core")
}

fn exports_start(bytes: &[u8]) -> bool {
    Parser::new(0)
        .parse_all(bytes)
        .any(|payload| match payload.unwrap() {
            Payload::ExportSection(section) => {
                section.into_iter().any(|e| e.unwrap().name == "_start")
            }
            _ => false,
        })
}
