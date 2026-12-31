//! Integration tests for `prpl-backend-llvm` sharded TU compilation, LTO flags, and PCO PIR verification.

use prpl_backend_llvm::{LlvmOptConfig, compile_native_units, emit_llvm_ir_with_pco};

#[test]
fn native_flags_distinguish_single_tu_and_multi_tu_lto() {
    let cfg = LlvmOptConfig::default();
    let single = cfg.native_flags_for_units(false);
    let multi = cfg.native_flags_for_units(true);
    assert!(single.iter().any(|f| f == "-flto"));
    assert!(!single.iter().any(|f| f == "-flto=thin"));
    assert!(multi.iter().any(|f| f == "-flto=thin"));
    assert!(!multi.iter().any(|f| f == "-flto"));
}

#[test]
fn emit_llvm_ir_with_pco_rejects_invalid_pir() {
    let parsed = prpl_syntax::parse("fn id(x: int): int { return x }\n", "bad.prpl");
    let checked = prpl_check::check_program(&parsed.program, "bad.prpl");
    let mut bad = prpl_pir::lower_program(&parsed.program, &checked);
    bad.functions[0].param_defaults.push(None);
    assert!(emit_llvm_ir_with_pco(&bad, "x86_64-unknown-linux-gnu").is_err());
}

#[test]
fn compile_native_units_builds_sharded_tus_and_reports_errors() {
    let dir = tempfile::tempdir().unwrap();
    let out_bin = dir
        .path()
        .join("sharded_app")
        .with_extension(std::env::consts::EXE_EXTENSION);
    let units = prpl_backend_c11::NativeUnits {
        entry: concat!(
            "extern int rt_base(void);\n",
            "extern int fn_add(int a, int b);\n",
            "int main(void) { return fn_add(rt_base(), 2) == 42 ? 0 : 1; }\n",
        )
        .to_owned(),
        runtime: vec![(
            "rt".to_owned(),
            "int rt_base(void) { return 40; }\n".to_owned(),
        )],
        functions: vec![(
            "f0".to_owned(),
            "int fn_add(int a, int b) { return a + b; }\n".to_owned(),
        )],
    };
    let opts = LlvmOptConfig {
        opt_level_3: false,
        lto: false,
        simd_vectorize: false,
        ..LlvmOptConfig::default()
    };
    let report1 = compile_native_units(&units, &out_bin, &opts).unwrap();
    assert!(report1.binary_bytes > 0);
    assert_eq!(report1.sha256.len(), 64);
    assert!(
        std::process::Command::new(&out_bin)
            .status()
            .unwrap()
            .success()
    );

    let out_bin2 = dir
        .path()
        .join("sharded_app_2")
        .with_extension(std::env::consts::EXE_EXTENSION);
    let report2 = compile_native_units(&units, &out_bin2, &opts).unwrap();
    assert_eq!(report1.sha256, report2.sha256);
    assert_eq!(report1.binary_bytes, report2.binary_bytes);

    let bad_tu = prpl_backend_c11::NativeUnits {
        entry: "int main(void) { return 0; }\n".to_owned(),
        runtime: vec![(
            "bad".to_owned(),
            "this is not valid C syntax ;;;".to_owned(),
        )],
        functions: vec![],
    };
    assert!(compile_native_units(&bad_tu, &dir.path().join("bad_tu"), &opts).is_err());

    let bad_link = prpl_backend_c11::NativeUnits {
        entry: concat!(
            "extern int missing_sym_xyz(void);\n",
            "int main(void) { return missing_sym_xyz(); }\n",
        )
        .to_owned(),
        runtime: vec![(
            "ok".to_owned(),
            "int helper_ok(void) { return 1; }\n".to_owned(),
        )],
        functions: vec![],
    };
    assert!(compile_native_units(&bad_link, &dir.path().join("bad_link"), &opts).is_err());
}
