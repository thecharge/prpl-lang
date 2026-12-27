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
fn loop_predicate_edit_rebuilds_one_object_and_recovers() {
    if std::env::var_os(CASE).is_none() {
        run_cache_case(
            "loop_predicate_edit_rebuilds_one_object_and_recovers",
            "custom",
        );
        return;
    }
    let build = |cutoff: i32, events: [&str; 2], expected: &[u8]| {
        let src = format!(
            "fn keep(x: int): bool {{ return x >= {cutoff} }}\n\
             fn finish(x: int): int {{ return x + 1 }}\n\
             fn total(n: int): int {{\n\
                 let xs = fill(n, 5)\n\
                 let mut value = 0\n\
                 for i in 0..n {{ if keep(i) {{ value += xs[i] }} }}\n\
                 return finish(value)\n\
             }}\nprint(total(4))\n"
        );
        let parsed = prpl_syntax::parse(&src, "predicate.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "predicate.prpl");
        assert!(checked.diags.is_empty(), "{:?}", checked.diags);
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        let units = prpl_backend_c11::emit_native_units(&pir).unwrap();
        let bin = Path::new("./program");
        let mut tracer = prpl_pir::PassTracer::default();
        let opts = BuildOptions {
            opt_level: 3,
            ..BuildOptions::default()
        };
        prpl_backend_c11::compile_units(&units, bin, &opts, &mut tracer).unwrap();
        assert_eq!(tracer.spans().len(), events.len());
        for (span, event) in tracer.spans().iter().zip(events) {
            assert!(span.name.starts_with(event), "{}", span.name);
        }
        let result = Command::new(bin).output().unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, expected);
    };
    build(
        2,
        ["c11.object.compile.entry.", "c11.object.compile.finish."],
        b"11\n",
    );
    build(
        3,
        ["c11.object.compile.entry.", "c11.object.hit.finish."],
        b"6\n",
    );
    build(
        2,
        ["c11.object.hit.entry.", "c11.object.hit.finish."],
        b"11\n",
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

#[test]
#[cfg(unix)]
fn intact_zig_hit_needs_no_source_scratch_but_a_miss_does() {
    if std::env::var_os(CASE).is_none() {
        run_cache_case(
            "intact_zig_hit_needs_no_source_scratch_but_a_miss_does",
            "custom",
        );
        return;
    }
    let source = "int main(void) { return 12; }";
    let output = Path::new("program");
    let opts = BuildOptions {
        target: CrossTarget::LinuxX86_64,
        ..BuildOptions::default()
    };
    if let Ok(code) = std::env::var(CASE)
        && code != "custom"
    {
        assert_eq!(
            compile_c11_with_options(&code, output, &opts).is_ok(),
            code == source
        );
        return;
    }
    compile_c11_with_options(source, output, &opts).unwrap();
    let expected = fs::read(output).unwrap();
    let retry = |code: &str| {
        let run = Command::new(std::env::current_exe().unwrap())
            .env(
                "TMPDIR",
                std::env::current_dir().unwrap().join("unavailable"),
            )
            .env(CASE, code)
            .args([
                "--exact",
                "intact_zig_hit_needs_no_source_scratch_but_a_miss_does",
            ])
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stdout)
        );
    };
    fs::write(output, b"old").unwrap();
    retry(source);
    assert_eq!(fs::read(output).unwrap(), expected);
    retry("int main(void) { return 13; }");
    assert_eq!(fs::read(output).unwrap(), expected);
}

#[test]
#[cfg(target_os = "linux")]
fn llvm_cache_tracks_the_running_compiler_only_when_enabled() {
    use prpl_backend_c11::cas_cache::llvm_key;
    const TEST: &str = "llvm_cache_tracks_the_running_compiler_only_when_enabled";
    let Ok(case) = std::env::var(CASE) else {
        run_cache_case(TEST, "disabled");
        run_cache_case(TEST, "custom");
        return;
    };
    let compiler = Path::new("compiler");
    fs::write(compiler, "first").unwrap();
    let key = || llvm_key("source", &["-O3".to_owned()], compiler);
    let first = key();
    let cache = Path::new("custom/cas");
    if case == "disabled" {
        assert_eq!(first, None);
        assert!(!cache.exists());
        return;
    }
    let first = first.unwrap();
    assert_eq!(key().as_deref(), Some(first.as_str()));
    let images: Vec<_> = fs::read_dir(cache)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.extension().is_some_and(|ext| ext == "image"))
        .collect();
    assert_eq!(images.len(), 1);
    let record = fs::read_to_string(&images[0]).unwrap();
    assert_eq!(record.len(), 128);
    assert_eq!(&record[..64], prpl_query::current_exe_sha256());
    fs::write(compiler, "replacement").unwrap();
    assert_ne!(key().unwrap(), first);
}
