//! Unit tests for `prpl-backend` capability facade & selection precedence (`Task 6.5`).

use prpl_backend::{
    BackendAdapter, BackendSelection, TargetCap, TargetCapabilities, validate_adapter_capabilities,
};
use prpl_pir::PirModule;

struct EmbeddedStub;

impl BackendAdapter for EmbeddedStub {
    fn name(&self) -> &'static str {
        "embedded-c11"
    }

    fn capabilities(&self) -> TargetCapabilities {
        TargetCapabilities::empty()
    }

    fn emit(&self, _module: &PirModule) -> Result<String, String> {
        Ok(String::new())
    }
}

#[test]
fn selection_precedence_prefers_cli_then_stage_then_build_then_c11() {
    let def = BackendSelection::default();
    assert_eq!(def.resolve(), "c11");

    let build = BackendSelection {
        build_backend: Some("llvm".to_owned()),
        ..BackendSelection::default()
    };
    assert_eq!(build.resolve(), "llvm");

    let stage = BackendSelection {
        stage_backend: Some("cranelift".to_owned()),
        ..build.clone()
    };
    assert_eq!(stage.resolve(), "cranelift");

    let cli = BackendSelection {
        cli_backend: Some("wasm-lite".to_owned()),
        ..stage
    };
    assert_eq!(cli.resolve(), "wasm-lite");
}

#[test]
fn capability_validation_rejects_unsupported_caps_clearly() {
    let adapter = EmbeddedStub;
    assert!(validate_adapter_capabilities(&adapter, TargetCapabilities::empty()).is_ok());

    let need = TargetCapabilities::empty()
        .with(TargetCap::Threads)
        .with(TargetCap::Gpu)
        .with(TargetCap::Spill);
    let err = validate_adapter_capabilities(&adapter, need).unwrap_err();
    assert!(err.contains("embedded-c11"));
    assert!(err.contains("threads"));
    assert!(err.contains("@gpu kernels"));
    assert!(err.contains("disk spill"));
}
