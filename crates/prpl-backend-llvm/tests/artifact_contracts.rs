//! Exercise staging, real compiler failures and the import audit boundary.
use prpl_backend_llvm::{
    LlvmOptConfig, SimdIsa, WasiCapabilities, WasmTarget, compile_native_o3_simd,
    compile_wasm_via_llvm, emit_simd_kernel_asm, parse_wasm_imports,
};
use std::fs;

fn program() -> prpl_pir::PirModule {
    let source = prpl_syntax::parse("print(42)", "main.prpl");
    assert!(source.diags.is_empty());
    let checked = prpl_check::check_program(&source.program, "main.prpl");
    prpl_pir::lower_program(&source.program, &checked)
}

#[test]
fn compiler_does_not_replace_neighboring_files() {
    let dir = tempfile::tempdir().unwrap();
    let neighbors = [
        "app.wasm.c",
        "app.opt.c",
        "prpl_simd_kernel.c",
        "prpl_simd_kernel.s",
    ];
    for name in neighbors {
        fs::write(dir.path().join(name), "prior contents").unwrap();
    }
    let wasm = dir.path().join("app.wasm");
    let bin = dir.path().join("app");
    let module = program();
    let report = compile_wasm_via_llvm(
        &module,
        WasmTarget::BrowserUnknown,
        WasiCapabilities::default(),
        &wasm,
    )
    .unwrap();
    assert_eq!(report.wasm_bytes, fs::read(&wasm).unwrap().len());
    assert!(report.imports.is_empty());
    let native = compile_native_o3_simd(&module, &bin, &LlvmOptConfig::default()).unwrap();
    assert!(!native.flags.iter().any(|flag| flag == "-static"));
    let asm = emit_simd_kernel_asm(SimdIsa::Avx2, dir.path()).unwrap();
    assert!(asm.contains("prpl_vec_fma"));
    for name in neighbors {
        assert_eq!(
            fs::read_to_string(dir.path().join(name)).unwrap(),
            "prior contents"
        );
    }
    assert_eq!(
        fs::read_dir(dir.path()).unwrap().count(),
        neighbors.len() + 2
    );
}

#[test]
fn failed_profile_build_keeps_last_binary_and_allows_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("app");
    fs::write(&bin, "previous").unwrap();
    let module = program();
    let mut opts = LlvmOptConfig {
        pgo_profile: Some(dir.path().join("missing.profdata").display().to_string()),
        simd_isa: SimdIsa::Avx2,
        ..LlvmOptConfig::default()
    };
    let error = compile_native_o3_simd(&module, &bin, &opts).unwrap_err();
    assert!(error.contains("missing.profdata"), "{error}");
    assert_eq!(fs::read(&bin).unwrap(), b"previous");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    opts.pgo_profile = None;
    let report = compile_native_o3_simd(&module, &bin, &opts).unwrap();
    assert_eq!(fs::read(&bin).unwrap().len(), report.binary_bytes);
    for expected in ["-static", "-target", "x86_64-linux-musl", "-mcpu=x86_64_v3"] {
        assert!(report.flags.iter().any(|flag| flag == expected));
    }
}

#[test]
fn import_audit_never_accepts_a_partial_result() {
    assert!(parse_wasm_imports(b"\0asm\x0d\0\x01\0").is_err());
    let valid = b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x02\x07\x01\x01m\x01f\0\0";
    for end in [0, 4, 7, 9, 13, 16, 19, 21, 22] {
        assert!(parse_wasm_imports(&valid[..end]).is_err());
    }
    for (index, byte) in [
        (0, 1),
        (4, 2),
        (16, 2),
        (18, b':'),
        (20, b':'),
        (20, 0xff),
        (22, 1),
    ] {
        let mut bad = valid.to_vec();
        bad[index] = byte;
        assert_eq!(
            parse_wasm_imports(&bad).unwrap_err(),
            "emitted artifact is not a valid WebAssembly binary"
        );
    }
    let mut trailing = valid.to_vec();
    trailing.extend_from_slice(&valid[14..]);
    assert!(parse_wasm_imports(&trailing).is_err());
    assert!(parse_wasm_imports(&valid[..8]).unwrap().is_empty());
    assert_eq!(parse_wasm_imports(valid).unwrap(), ["m::f"]);
}

#[path = "common/component.rs"]
mod component;

#[test]
fn file_access_changes_wasi_imports_but_never_browser_imports() {
    let source = include_str!("../../../tests/language/builtins/read.prpl");
    let parsed = prpl_syntax::parse(source, "read.prpl");
    assert!(parsed.diags.is_empty());
    let checked = prpl_check::check_program(&parsed.program, "read.prpl");
    let module = prpl_pir::lower_program(&parsed.program, &checked);
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("reader.wasm");
    let none = WasiCapabilities::default();
    for target in [
        WasmTarget::WasiP1,
        WasmTarget::WasiP2,
        WasmTarget::BrowserUnknown,
    ] {
        for caps in [none, none.allow_fs()] {
            let report = compile_wasm_via_llvm(&module, target, caps, &output).unwrap();
            let bytes = fs::read(&output).unwrap();
            assert_eq!(report.wasm_bytes, bytes.len());
            assert_eq!(
                report.sha256,
                format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(&bytes))
            );
            let core = if target == WasmTarget::WasiP2 {
                assert!(parse_wasm_imports(&bytes).is_err());
                component::command_core(&bytes)
            } else {
                assert!(wasmparser::Parser::is_core_wasm(&bytes));
                bytes.as_slice()
            };
            let imports = parse_wasm_imports(core).unwrap();
            assert_eq!(report.imports, imports);
            let hosted = target != WasmTarget::BrowserUnknown;
            assert_eq!(
                imports.iter().any(|name| name.ends_with("::path_open")),
                hosted && caps.has_fs(),
                "{target:?} {caps:?} {imports:?}"
            );
            if !hosted {
                assert!(imports.is_empty());
            }
        }
    }
}
