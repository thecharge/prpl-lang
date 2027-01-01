//! Integration tests for `prpl-backend-llvm` sharded TU compilation, LTO flags, and PCO PIR verification.

use prpl_backend_llvm::{
    LlvmOptConfig, compile_native_source, compile_native_units, emit_llvm_ir_with_pco,
};
use prpl_constants::{CACHE_DIR_ENV, env};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const MODE_ENV: &str = "PRPL_TEST_R12_MODE";
const OUT_ENV: &str = "PRPL_TEST_R12_OUT";

fn sample_units() -> prpl_backend_c11::NativeUnits {
    prpl_backend_c11::NativeUnits {
        entry: concat!(
            "extern int rt_base(void);\n",
            "extern int fn_add(int a, int b);\n",
            "extern const char *rt_file(void);\n",
            "int main(void) {\n",
            "    return (fn_add(rt_base(), 2) == 42 && rt_file()[0] == '/') ? 0 : 1;\n",
            "}\n",
        )
        .to_owned(),
        runtime: vec![(
            "rt".to_owned(),
            concat!(
                "int rt_base(void) { return 40; }\n",
                "const char *rt_file(void) { return __FILE__; }\n",
            )
            .to_owned(),
        )],
        functions: vec![(
            "f0".to_owned(),
            "int fn_add(int a, int b) { return a + b; }\n".to_owned(),
        )],
    }
}

fn run_isolated_child(test_name: &str, mode: &str, out_bin: &Path, cache_dir: Option<&Path>) {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.env(MODE_ENV, mode).env(OUT_ENV, out_bin);
    match cache_dir {
        Some(dir) => {
            cmd.env_remove(env::NO_CACHE).env(CACHE_DIR_ENV, dir);
        }
        None => {
            cmd.env(env::NO_CACHE, "1").env_remove(CACHE_DIR_ENV);
        }
    }
    let output = cmd.args(["--exact", test_name]).output().unwrap();
    assert!(output.status.success(), "{mode}: {output:?}");
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn build_for_mode(mode: &str, out_bin: &Path) {
    let units = sample_units();
    match mode {
        "units_o2" => {
            let opts = LlvmOptConfig {
                opt_level_3: false,
                lto: false,
                simd_vectorize: false,
                ..LlvmOptConfig::default()
            };
            compile_native_units(&units, out_bin, &opts).unwrap();
        }
        "units_o3_lto" => {
            compile_native_units(&units, out_bin, &LlvmOptConfig::default()).unwrap();
        }
        "single_source" => {
            let src = concat!(
                "const char *src_path(void) { return __FILE__; }\n",
                "int main(void) { return src_path()[0] == '/' ? 0 : 1; }\n",
            );
            let opts = LlvmOptConfig {
                opt_level_3: false,
                lto: false,
                simd_vectorize: false,
                ..LlvmOptConfig::default()
            };
            compile_native_source(src, out_bin, &opts).unwrap();
        }
        other => panic!("unexpected mode: {other}"),
    }
}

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
    let units = sample_units();
    let opts = LlvmOptConfig {
        opt_level_3: false,
        lto: false,
        simd_vectorize: false,
        ..LlvmOptConfig::default()
    };
    let report1 = compile_native_units(&units, &out_bin, &opts).unwrap();
    assert!(report1.binary_bytes > 0);
    assert_eq!(report1.sha256.len(), 64);
    assert!(Command::new(&out_bin).status().unwrap().success());

    let out_bin2 = dir
        .path()
        .join("sharded_app_2")
        .with_extension(std::env::consts::EXE_EXTENSION);
    let report2 = compile_native_units(&units, &out_bin2, &opts).unwrap();
    assert_eq!(report1.sha256, report2.sha256);
    assert_eq!(report1.binary_bytes, report2.binary_bytes);
    let bytes1 = fs::read(&out_bin).unwrap();
    let bytes2 = fs::read(&out_bin2).unwrap();
    assert_eq!(bytes1, bytes2);
    assert!(!contains_subslice(
        &bytes1,
        dir.path().as_os_str().as_encoded_bytes()
    ));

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

#[test]
fn cold_builds_are_byte_for_byte_reproducible() {
    if let Ok(mode) = std::env::var(MODE_ENV) {
        let out_bin = PathBuf::from(std::env::var_os(OUT_ENV).unwrap());
        build_for_mode(&mode, &out_bin);
        return;
    }

    for mode in ["units_o2", "units_o3_lto", "single_source"] {
        let dir1 = tempfile::tempdir().unwrap();
        let dir2 = tempfile::tempdir().unwrap();
        let out1 = dir1
            .path()
            .join(format!("{mode}_1"))
            .with_extension(std::env::consts::EXE_EXTENSION);
        let out2 = dir2
            .path()
            .join(format!("{mode}_2"))
            .with_extension(std::env::consts::EXE_EXTENSION);
        run_isolated_child(
            "cold_builds_are_byte_for_byte_reproducible",
            mode,
            &out1,
            None,
        );
        run_isolated_child(
            "cold_builds_are_byte_for_byte_reproducible",
            mode,
            &out2,
            None,
        );

        let bytes1 = fs::read(&out1).unwrap();
        let bytes2 = fs::read(&out2).unwrap();
        assert_eq!(bytes1, bytes2, "{mode}: cold builds diverged");
        assert!(
            !contains_subslice(&bytes1, dir1.path().as_os_str().as_encoded_bytes()),
            "{mode}: ELF leaked temporary directory path"
        );
        assert!(Command::new(&out1).status().unwrap().success());
    }
}

#[test]
fn warm_cache_reuse_produces_identical_sharded_binary() {
    if std::env::var_os(MODE_ENV).is_some() {
        let out1 = PathBuf::from(std::env::var_os(OUT_ENV).unwrap());
        let out2 = out1.with_file_name(format!(
            "warm_second{}",
            if std::env::consts::EXE_EXTENSION.is_empty() {
                String::new()
            } else {
                format!(".{}", std::env::consts::EXE_EXTENSION)
            }
        ));
        let units = sample_units();
        let opts = LlvmOptConfig {
            opt_level_3: false,
            lto: false,
            simd_vectorize: false,
            ..LlvmOptConfig::default()
        };
        let cold = compile_native_units(&units, &out1, &opts).unwrap();
        let cache_cas = PathBuf::from(std::env::var_os(CACHE_DIR_ENV).unwrap()).join("cas");
        assert!(
            fs::read_dir(&cache_cas).unwrap().next().is_some(),
            "expected warm cache to be populated in {}",
            cache_cas.display()
        );
        let warm = compile_native_units(&units, &out2, &opts).unwrap();
        assert_eq!(cold.sha256, warm.sha256);
        assert_eq!(fs::read(&out1).unwrap(), fs::read(&out2).unwrap());
        assert!(Command::new(&out2).status().unwrap().success());
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let cache_dir = tempfile::tempdir().unwrap();
    let out1 = dir
        .path()
        .join("warm_first")
        .with_extension(std::env::consts::EXE_EXTENSION);
    run_isolated_child(
        "warm_cache_reuse_produces_identical_sharded_binary",
        "warm",
        &out1,
        Some(cache_dir.path()),
    );
}
