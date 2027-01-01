//! Exercise the real LLVM compiler and cache in isolated child processes.
use prpl_backend::toolchain;
use prpl_backend_c11::cas_cache::{llvm_key, store_cached_binary, try_restore_cached_binary};
use prpl_backend_llvm::{LlvmOptConfig, compile_native_source};
use prpl_constants::{CACHE_DIR_ENV, env};
use prpl_test_support::TempWorkspace;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

const CASE: &str = "PRPL_TEST_LLVM_CACHE_CASE";
const SOURCE: &str = "#include <stdio.h>\nint main(void) { return puts(__FILE__) < 0; }\n";

fn run_child(case: &str) {
    let workspace = TempWorkspace::new("llvm_cache");
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .current_dir(workspace.path())
        .env(CASE, case)
        .env_remove(env::NO_CACHE)
        .env(CACHE_DIR_ENV, workspace.path().join("cache"));
    if case == "missing" {
        child.env_remove(env::PATH);
    }
    let output = child
        .args([
            "--exact",
            "native_compilation_preserves_cache_and_profile_boundaries",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{case}: {output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("test result: ok. 1 passed;"),
        "{case}: {output:?}"
    );
}

#[test]
fn native_compilation_preserves_cache_and_profile_boundaries() {
    match std::env::var(CASE).as_deref() {
        Ok("missing") => missing_compiler_preserves_output(),
        Ok("cache") => check_cache(),
        Ok(other) => panic!("unexpected case: {other}"),
        Err(_) => {
            run_child("missing");
            run_child("cache");
        }
    }
}

fn missing_compiler_preserves_output() {
    let output = Path::new("program");
    fs::write(output, b"prior").unwrap();
    let err = compile_native_source(SOURCE, output, &LlvmOptConfig::default()).unwrap_err();
    assert!(err.starts_with("invoke zig cc -O3:"), "{err}");
    assert_eq!(fs::read(output).unwrap(), b"prior");
}

fn key(source: &str, opts: &LlvmOptConfig) -> String {
    let compiler = toolchain::command("zig").unwrap();
    llvm_key(
        source,
        &opts.native_flags(),
        Path::new(compiler.get_program()),
    )
    .unwrap()
}

fn check_cache() {
    let opts = LlvmOptConfig::default();
    let output = Path::new("program");
    let snapshot = Path::new("snapshot");
    let identity = key(SOURCE, &opts);
    fs::write(output, b"prior").unwrap();
    let cold = compile_native_source(SOURCE, output, &opts).unwrap();
    let bytes = fs::read(output).unwrap();
    assert_ne!(bytes, b"prior");
    assert_eq!(cold.binary_bytes, bytes.len());
    assert_eq!(cold.sha256, format!("{:x}", Sha256::digest(&bytes)));
    assert!(try_restore_cached_binary(&identity, snapshot));
    assert_eq!(fs::read(snapshot).unwrap(), bytes);

    // Warm cache restores the exact cold binary without invoking the compiler.
    fs::write(output, b"stale").unwrap();
    let warm = compile_native_source(SOURCE, output, &opts).unwrap();
    assert_eq!(warm, cold);
    assert_eq!(fs::read(output).unwrap(), bytes);
    reject_profile_reuse(snapshot, output);
    assert_eq!(fs::read(output).unwrap(), bytes);

    // Reject a damaged artifact, rebuild byte-for-byte reproducibly, and repair the cache entry.
    fs::write(output, b"stale").unwrap();
    fs::write(format!("cache/cas/{identity}.bin"), b"broken").unwrap();
    let repaired = compile_native_source(SOURCE, output, &opts).unwrap();
    assert_eq!(repaired.sha256, cold.sha256);
    assert_eq!(fs::read(output).unwrap(), bytes);
    assert_eq!(
        fs::read(format!("cache/cas/{identity}.bin")).unwrap(),
        bytes
    );
    assert!(try_restore_cached_binary(&identity, snapshot));
    assert_eq!(fs::read(snapshot).unwrap(), bytes);
}

fn reject_profile_reuse(snapshot: &Path, output: &Path) {
    // A prior receipt must never hide an input error when a profile is selected.
    let rejected = "#error profile input must be compiled\n";
    for (generate, profile) in [
        (Some("out.profraw"), None),
        (None, Some("missing.profdata")),
    ] {
        let opts = LlvmOptConfig {
            pgo_generate: generate.map(str::to_owned),
            pgo_profile: profile.map(str::to_owned),
            ..LlvmOptConfig::default()
        };
        let identity = key(rejected, &opts);
        store_cached_binary(&identity, snapshot);
        assert!(try_restore_cached_binary(&identity, Path::new("receipt")));
        let error = compile_native_source(rejected, output, &opts).unwrap_err();
        assert!(
            error.contains("profile input must be compiled") || error.contains("missing.profdata"),
            "{error}"
        );
    }
}
