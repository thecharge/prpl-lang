//! Exercise cache precedence and recovery without changing the parent process environment.
use prpl_backend_c11::cas_cache::{content_hash, store_cached_binary, try_restore_cached_binary};
use prpl_backend_c11::{BuildOptions, CrossTarget, compile_c11_with_options};
use prpl_constants::{CACHE_DIR_ENV, env::NO_CACHE};
use std::fs;
use std::path::Path;
use std::process::Command;

const CASE: &str = prpl_constants::env::TEST_BINARY_CACHE_CASE;

#[test]
fn legacy_cache_accepts_plain_builds_and_excludes_each_sanitizer() {
    let source = "int main(void) { return 7; }";
    let opts = BuildOptions::default();
    let plain = content_hash(source, &opts);
    // Plain builds are deterministic across calls, while each sanitizer or matrix flag
    // (sanitize, tsan, small, deterministic, mem_engine) produces a distinct cache key.
    assert_eq!(content_hash(source, &opts), plain);
    for (sanitize, tsan) in [(true, false), (false, true), (true, true)] {
        let options = BuildOptions {
            sanitize,
            tsan,
            ..opts.clone()
        };
        assert_ne!(content_hash(source, &options), plain);
    }
    let slab_source = "#define PRPL_MEM_ENGINE_SLAB 1\nint main(void) { return 7; }";
    assert_ne!(content_hash(slab_source, &opts), plain);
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

fn spawn_obj_cache_case(test: &str, mode: &str) {
    use prpl_backend_c11::cas_cache::object::OBJ_CACHE_ENV;
    let scratch = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.current_dir(scratch.path()).env(CASE, mode);
    for var in [
        CACHE_DIR_ENV,
        OBJ_CACHE_ENV,
        "XDG_CACHE_HOME",
        "HOME",
        NO_CACHE,
    ] {
        child.env_remove(var);
    }
    child.env("HOME", scratch.path().join("home"));
    child.env(OBJ_CACHE_ENV, scratch.path().join("obj-cache"));
    if mode == "disabled" {
        child.env(NO_CACHE, "1");
    }
    let out = child.args(["--exact", test]).output().unwrap();
    assert!(
        out.status.success(),
        "{mode}: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn object_cache_caches_runtime_c11_sources_and_respects_no_cache() {
    use prpl_backend_c11::cas_cache::object::compile_c_object_cached;
    const TEST: &str = "object_cache_caches_runtime_c11_sources_and_respects_no_cache";
    let Ok(case) = std::env::var(CASE) else {
        for mode in ["obj_cache", "disabled"] {
            spawn_obj_cache_case(TEST, mode);
        }
        return;
    };
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let rt = manifest.join("../../runtime/c11");
    let src = rt.join("prpl_slab.c");
    let hdr = rt.join("prpl_rt.h");
    let compiler = prpl_backend::toolchain::command("zig").ok().map(|c| {
        let p = Path::new(c.get_program()).to_path_buf();
        (
            p,
            vec![
                "cc".into(),
                "-target".into(),
                "native-linux-musl".into(),
                "-std=c11".into(),
                "-O2".into(),
                format!("-I{}", rt.display()),
            ],
        )
    });
    let Some((cc, cflags)) = compiler else {
        return;
    };
    let obj1 = Path::new("slab1.o");
    let obj2 = Path::new("slab2.o");
    let hit1 = compile_c_object_cached(
        &src,
        &[hdr.as_path()],
        &cc,
        &cflags,
        "native-linux-musl",
        obj1,
    )
    .unwrap();
    let hit2 = compile_c_object_cached(
        &src,
        &[hdr.as_path()],
        &cc,
        &cflags,
        "native-linux-musl",
        obj2,
    )
    .unwrap();
    assert!(!hit1, "first compile must be a miss");
    assert_eq!(
        hit2,
        case == "obj_cache",
        "second compile hit must match cache mode {case}"
    );
    assert_eq!(
        fs::read(obj1).unwrap(),
        fs::read(obj2).unwrap(),
        "cached and fresh .o must be bit-identical"
    );
}

#[test]
fn runtime_units_unicode_case_reuses_cached_object_across_edits() {
    if std::env::var_os(CASE).is_none() {
        run_cache_case(
            "runtime_units_unicode_case_reuses_cached_object_across_edits",
            "custom",
        );
        return;
    }
    let build = |word: &str, expect_hit: bool, expected: &[u8]| {
        let src = format!("print(`{word}`.upper())\n");
        let parsed = prpl_syntax::parse(&src, "case.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "case.prpl");
        assert!(checked.diags.is_empty(), "{:?}", checked.diags);
        let pir = prpl_pir::lower_program(&parsed.program, &checked);
        let units = prpl_backend_c11::emit_native_units(&pir).unwrap();
        assert!(units.runtime.iter().any(|(n, _)| n == "unicode_case"));
        let bin = Path::new("./case_bin");
        let mut tracer = prpl_pir::PassTracer::default();
        prpl_backend_c11::compile_units(&units, bin, &BuildOptions::default(), &mut tracer)
            .unwrap();
        let expected_prefix = if expect_hit {
            "c11.object.hit.unicode_case."
        } else {
            "c11.object.compile.unicode_case."
        };
        assert!(
            tracer
                .spans()
                .iter()
                .any(|s| s.name.starts_with(expected_prefix)),
            "spans: {:?}",
            tracer.spans().iter().map(|s| &s.name).collect::<Vec<_>>()
        );
        let result = Command::new(bin).output().unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, expected);
    };
    build("hello", false, b"HELLO\n");
    build("world", true, b"WORLD\n");
}
