//! Exercise cache precedence and recovery without changing the parent process environment.
use prpl_backend_c11::cas_cache::{content_hash, store_cached_binary, try_restore_cached_binary};
use prpl_backend_c11::{BuildOptions, CrossTarget, compile_c11_with_options};
use prpl_constants::{CACHE_DIR_ENV, env::NO_CACHE};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

const CASE: &str = "PRPL_TEST_BINARY_CACHE_CASE";

#[test]
fn legacy_cache_accepts_plain_builds_and_excludes_each_sanitizer() {
    let source = "int main(void) { return 7; }";
    let opts = BuildOptions::default();
    // Frozen v2 cache layout bound to sha256(current_exe()). Separate flag bytes distinguish build modes.
    let prefix = format!(
        "prpl-cas-v2:{}:{}-{}:{}:{}:",
        prpl_query::current_exe_sha256(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::env::var("CC").unwrap_or_default(),
        opts.target.zig_triple(),
    );
    for (sanitize, tsan) in [(false, false), (true, false), (false, true)] {
        let flags = [opts.opt_level, u8::from(sanitize), u8::from(tsan), 1, 0];
        let legacy = Sha256::new()
            .chain_update(&prefix)
            .chain_update(flags)
            .chain_update(b":")
            .chain_update(source)
            .finalize();
        let options = BuildOptions {
            sanitize,
            tsan,
            ..opts
        };
        let current = content_hash(source, &options);
        assert_eq!(current == format!("{legacy:x}"), !sanitize && !tsan);
    }
}

#[test]
fn binary_cache_location_and_bypass() {
    if let Ok(case) = std::env::var(CASE) {
        exercise_cache(&case);
        return;
    }
    for case in ["custom", "xdg", "home", "disabled", "unset"] {
        run_cache_case("binary_cache_location_and_bypass", case);
    }
}

fn run_cache_case(test: &str, case: &str) {
    let scratch = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.current_dir(scratch.path()).env(CASE, case);
    for var in [CACHE_DIR_ENV, "XDG_CACHE_HOME", "HOME", NO_CACHE] {
        child.env_remove(var);
    }
    if case != "unset" {
        child.env("HOME", "home");
    }
    if matches!(case, "custom" | "xdg" | "disabled") {
        child.env("XDG_CACHE_HOME", "xdg");
    }
    if matches!(case, "custom" | "disabled") {
        child.env(CACHE_DIR_ENV, "custom");
    }
    if case == "disabled" {
        child.env(NO_CACHE, "1");
    }
    let output = child.args(["--exact", test]).output().unwrap();
    assert!(
        output.status.success(),
        "{case}: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn rejects_cached_foreign_sanitizer_builds_before_writing_output() {
    if std::env::var_os(CASE).is_none() {
        run_cache_case(
            "rejects_cached_foreign_sanitizer_builds_before_writing_output",
            "custom",
        );
        return;
    }
    let source = "int main(void) { return 0; }";
    let stale = Path::new("legacy.bin");
    fs::write(stale, b"wrong architecture").unwrap();
    let output = Path::new("foreign-output");
    for tsan in [false, true] {
        let options = BuildOptions {
            target: CrossTarget::LinuxAarch64,
            sanitize: !tsan,
            tsan,
            ..BuildOptions::default()
        };
        let key = content_hash(source, &options);
        store_cached_binary(&key, stale);
        assert!(Path::new("custom/cas").join(format!("{key}.bin")).is_file());
        let error = compile_c11_with_options(source, output, &options).unwrap_err();
        assert_eq!(error, prpl_diag::error_text!(cross_sanitizer_unsupported));
        assert!(!output.exists());
    }
}

#[test]
fn unsafe_cache_keys_cannot_write_files() {
    if std::env::var_os(CASE).is_none() {
        run_cache_case("unsafe_cache_keys_cannot_write_files", "custom");
        return;
    }
    let source = Path::new("source");
    fs::write(source, b"compiled program").unwrap();
    store_cached_binary("valid", source);
    let dir = Path::new("custom/cas");
    assert!(dir.join("valid.bin").is_file());
    for key in ["", "../escape", "sub/file", "file.ext"] {
        store_cached_binary(key, source);
        assert!(!dir.join(format!("{key}.bin")).exists());
    }
}

fn exercise_cache(case: &str) {
    let source = Path::new("source");
    let restored = Path::new("restored");
    fs::write(source, b"compiled program").unwrap();
    assert!(!try_restore_cached_binary("missing", restored));
    store_cached_binary("entry", source);
    let root = match case {
        "custom" => "custom/cas",
        "xdg" => "xdg/prpl/cas",
        "home" => "home/.cache/prpl/cas",
        _ => {
            assert_eq!(fs::read_dir(".").unwrap().count(), 1);
            let dir = Path::new("custom/cas");
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("entry.bin"), b"preexisting").unwrap();
            assert!(!try_restore_cached_binary("entry", restored));
            assert!(!restored.exists());
            return;
        }
    };
    let entry = Path::new(root).join("entry.bin");
    assert_eq!(fs::read(entry).unwrap(), b"compiled program");
    fs::write(source, b"different contents").unwrap();
    store_cached_binary("entry", source);
    assert!(try_restore_cached_binary("entry", restored));
    assert_eq!(fs::read(restored).unwrap(), b"compiled program");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            restored.metadata().unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            Path::new(root).metadata().unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}

#[test]
fn damaged_cache_is_recompiled_and_repaired() {
    if std::env::var_os(CASE).is_none() {
        run_cache_case("damaged_cache_is_recompiled_and_repaired", "custom");
        return;
    }
    let source = "int main(void) { return 7; }";
    let output = Path::new("program");
    let build = || compile_c11_with_options(source, output, &BuildOptions::default()).unwrap();
    build();
    let original = fs::read(output).unwrap();
    let entry = fs::read_dir("custom/cas")
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|ext| ext == "bin"))
        .unwrap();
    fs::write(&entry, b"damaged").unwrap();
    build();
    assert_eq!(fs::read(output).unwrap(), original);
    assert_eq!(fs::read(&entry).unwrap(), original);
    let receipt = entry.with_extension("bin.sha256");
    fs::remove_file(&receipt).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&entry, &receipt).unwrap();
    build();
    assert!(fs::symlink_metadata(receipt).unwrap().is_file());
    assert_eq!(fs::read(output).unwrap(), original);
    assert_eq!(Command::new("./program").status().unwrap().code(), Some(7));
}
