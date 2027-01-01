use super::*;

#[test]
fn object_key_sensitivity_to_source_flags_compiler_and_header_name() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let cc = dir.path().join("cc");
    let hdr = dir.path().join("hdr.h");
    fs::write(&cc, b"compiler-v1")?;
    fs::write(&hdr, b"#define X 1\n")?;
    let hdr_sha = hash_header_deps(&[hdr.as_path()])?;
    let flags = vec!["-O3".to_owned()];
    let k1 = object_key(
        "int f(void){return 1;}",
        &hdr_sha,
        &flags,
        "x86_64-linux-musl",
        &cc,
    )?;
    let k_src = object_key(
        "int f(void){return 2;}",
        &hdr_sha,
        &flags,
        "x86_64-linux-musl",
        &cc,
    )?;
    assert_ne!(k1, k_src);
    let k_flag = object_key(
        "int f(void){return 1;}",
        &hdr_sha,
        &["-O2".to_owned()],
        "x86_64-linux-musl",
        &cc,
    )?;
    assert_ne!(k1, k_flag);
    fs::write(&cc, b"compiler-v2")?;
    let k_cc = object_key(
        "int f(void){return 1;}",
        &hdr_sha,
        &flags,
        "x86_64-linux-musl",
        &cc,
    )?;
    assert_ne!(k1, k_cc);
    let hdr_b = dir.path().join("other.h");
    fs::write(&hdr_b, b"#define X 1\n")?;
    assert_ne!(
        hash_header_deps(&[hdr.as_path()])?,
        hash_header_deps(&[hdr_b.as_path()])?
    );
    Ok(())
}

#[test]
fn normalize_cflag_and_cache_entry_validation() {
    assert_eq!(
        normalize_cflag("-ffile-prefix-map=/tmp/x=/prpl"),
        "-ffile-prefix-map=<dir>=/prpl"
    );
    assert_eq!(
        normalize_cflag("-fdebug-prefix-map=/tmp/y=/prpl"),
        "-fdebug-prefix-map=<dir>=/prpl"
    );
    assert_eq!(
        normalize_cflag("-ffile-prefix-map=/tmp/x=/other"),
        "-ffile-prefix-map=/tmp/x=/other"
    );
    assert_eq!(
        normalize_cflag("-fdebug-prefix-map=/tmp/y=/other"),
        "-fdebug-prefix-map=/tmp/y=/other"
    );
    assert_eq!(normalize_cflag("-O2"), "-O2");

    assert!(object_cache_entry("").is_none());
    assert!(object_cache_entry("../escape").is_none());
    assert!(object_cache_entry("abc_def").is_none());
    let dir = tempfile::tempdir().unwrap();
    assert!(!restore_object("", &dir.path().join("x.o")));
    assert!(!restore_object("../bad", &dir.path().join("x.o")));
    store_object("../bad", &dir.path().join("missing.o")).unwrap();
}

#[test]
fn hash_header_deps_order_independent_and_errors_on_missing() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let a = dir.path().join("a.h");
    let b = dir.path().join("b.h");
    fs::write(&a, b"#define A 1\n")?;
    fs::write(&b, b"#define B 2\n")?;
    let h1 = hash_header_deps(&[a.as_path(), b.as_path()])?;
    let h2 = hash_header_deps(&[b.as_path(), a.as_path()])?;
    assert_eq!(h1, h2);
    assert_eq!(h1.len(), 64);
    assert!(hash_header_deps(&[dir.path().join("nope.h").as_path()]).is_err());
    Ok(())
}

#[cfg(unix)]
const ISOLATED_CASE_ENV: &str = prpl_constants::env::OBJECT_TEST_ISOLATED_CASE;

#[cfg(unix)]
fn run_in_isolated_cache_env(test_name: &str, mode: &str, cache_dir: &Path) {
    let scratch = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .current_dir(scratch.path())
        .env(ISOLATED_CASE_ENV, mode);
    for var in [
        prpl_constants::CACHE_DIR_ENV,
        OBJ_CACHE_ENV,
        prpl_constants::env::XDG_CACHE_HOME,
        prpl_constants::env::HOME,
        prpl_constants::env::NO_CACHE,
    ] {
        child.env_remove(var);
    }
    child.env(prpl_constants::env::HOME, scratch.path().join("home"));
    child.env(prpl_constants::CACHE_DIR_ENV, cache_dir);
    child.env(OBJ_CACHE_ENV, cache_dir);
    let out = child.args(["--exact", test_name]).output().unwrap();
    assert!(
        out.status.success(),
        "{mode} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
fn write_fake_compiler(dir: &Path) -> io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let fake_cc = dir.join("fake_cc.sh");
    fs::write(
        &fake_cc,
        "#!/bin/sh\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"-o\" ]; then out=\"$2\"; fi\n  shift\ndone\nprintf 'ELF-OBJ' > \"$out\"\n",
    )?;
    fs::set_permissions(&fake_cc, fs::Permissions::from_mode(0o755))?;
    Ok(fake_cc)
}

#[cfg(unix)]
#[test]
fn store_restore_and_compile_c_object_cached_with_fake_compiler() -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    const TEST: &str = "cas_cache::object::extra_tests::store_restore_and_compile_c_object_cached_with_fake_compiler";
    if std::env::var(ISOLATED_CASE_ENV).as_deref() != Ok("writable") {
        let isolated = tempfile::tempdir()?;
        let cache_dir = isolated.path().join("obj-cache");
        run_in_isolated_cache_env(TEST, "writable", &cache_dir);
        return Ok(());
    }

    let dir = tempfile::tempdir()?;
    let src = dir.path().join("unit.c");
    let hdr = dir.path().join("dep.h");
    fs::write(&src, b"int f(void) { return 42; }\n")?;
    fs::write(&hdr, b"#define F 42\n")?;

    let fake_cc = write_fake_compiler(dir.path())?;

    let out_obj = dir.path().join("nested").join("unit.o");
    let cflags = vec!["-O2".to_owned()];
    let hit1 = compile_c_object_cached(
        &src,
        &[hdr.as_path()],
        &fake_cc,
        &cflags,
        "x86_64-linux-musl",
        &out_obj,
    )
    .expect("first compile");
    assert!(!hit1);
    assert_eq!(fs::read(&out_obj)?, b"ELF-OBJ");

    let out_obj2 = dir.path().join("nested2").join("unit2.o");
    let hit2 = compile_c_object_cached(
        &src,
        &[hdr.as_path()],
        &fake_cc,
        &cflags,
        "x86_64-linux-musl",
        &out_obj2,
    )
    .expect("second compile");
    assert!(hit2, "second compile must hit the isolated object cache");
    assert_eq!(fs::read(&out_obj2)?, b"ELF-OBJ");

    let fail_cc = dir.path().join("fail_cc.sh");
    fs::write(&fail_cc, "#!/bin/sh\necho bad >&2\nexit 1\n")?;
    fs::set_permissions(&fail_cc, fs::Permissions::from_mode(0o755))?;
    let err = compile_c_object_cached(
        &src,
        &[hdr.as_path()],
        &fail_cc,
        &cflags,
        "x86_64-linux-musl",
        &dir.path().join("fail.o"),
    )
    .unwrap_err();
    assert!(err.contains("bad"));
    assert!(
        compile_c_object_cached(
            &dir.path().join("missing.c"),
            &[],
            &fake_cc,
            &cflags,
            "x86_64-linux-musl",
            &dir.path().join("m.o"),
        )
        .is_err()
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn compile_c_object_cached_falls_back_gracefully_when_cache_is_read_only() -> io::Result<()> {
    const TEST: &str = "cas_cache::object::extra_tests::compile_c_object_cached_falls_back_gracefully_when_cache_is_read_only";
    if std::env::var(ISOLATED_CASE_ENV).as_deref() != Ok("readonly") {
        let isolated = tempfile::tempdir()?;
        // A regular file blocks subdirectory creation with ENOTDIR even under root.
        let blocker = isolated.path().join("readonly-blocker");
        fs::write(&blocker, b"not-a-dir")?;
        let unwritable_cache = blocker.join("obj-cache");
        run_in_isolated_cache_env(TEST, "readonly", &unwritable_cache);
        return Ok(());
    }

    let dir = tempfile::tempdir()?;
    let src = dir.path().join("unit.c");
    let hdr = dir.path().join("dep.h");
    fs::write(&src, b"int g(void) { return 7; }\n")?;
    fs::write(&hdr, b"#define G 7\n")?;

    let fake_cc = write_fake_compiler(dir.path())?;
    let cflags = vec!["-O2".to_owned()];

    assert!(object_cache_dir().is_some());

    let out1 = dir.path().join("out1.o");
    let hit1 = compile_c_object_cached(
        &src,
        &[hdr.as_path()],
        &fake_cc,
        &cflags,
        "x86_64-linux-musl",
        &out1,
    )
    .expect("first compile must succeed when cache is read-only");
    assert!(!hit1);
    assert_eq!(fs::read(&out1)?, b"ELF-OBJ");

    let out2 = dir.path().join("out2.o");
    let hit2 = compile_c_object_cached(
        &src,
        &[hdr.as_path()],
        &fake_cc,
        &cflags,
        "x86_64-linux-musl",
        &out2,
    )
    .expect("second compile must fall back cleanly when cache is read-only");
    assert!(!hit2);
    assert_eq!(fs::read(&out2)?, b"ELF-OBJ");
    Ok(())
}
