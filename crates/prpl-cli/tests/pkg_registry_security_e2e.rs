//! End-to-end regression suite for Packaging/Registry Security A–C, Bugs #1–#6,
//! and Public/Private/Local registries (Task 15.15).

use prpl_test_support::ManifestBuilder;
use std::fs;
use std::process::Command;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

#[test]
#[allow(clippy::too_many_lines)]
fn pkg_registry_security_and_bugs_e2e() {
    let ws = tempfile::tempdir().unwrap();
    let reg_dir = ws.path().join("registry");
    let lib_dir = ws.path().join("bell");
    let app_dir = ws.path().join("app");
    fs::create_dir_all(&reg_dir).unwrap();
    fs::create_dir_all(&lib_dir).unwrap();
    fs::create_dir_all(&app_dir).unwrap();

    // Bug #1: package with NO [memory] table publishes cleanly (virtual 'auto' excluded).
    fs::write(
        lib_dir.join("pkg.toml"),
        ManifestBuilder::new("bell", "1.0.0")
            .level(2)
            .license("MIT")
            .owner("team@example.com")
            .description("Simple test library.")
            .raw_section("[[package.authors]]\nname = \"PRPL Team\"")
            .build_toml(),
    )
    .unwrap();
    fs::write(
        lib_dir.join("lib.prpl"),
        "export fn chime(n: int): int {\n    return n + 1\n}\n\ntest `chime works` {\n    assert(chime(41) == 42)\n}\n",
    )
    .unwrap();

    let pub_out = Command::new(prpl_bin())
        .current_dir(&lib_dir)
        .args(["publish", "--registry", reg_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        pub_out.status.success(),
        "publish failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&pub_out.stdout),
        String::from_utf8_lossy(&pub_out.stderr)
    );

    // Bug #2 & Bug #5: consume from local folder registry + bare-name license exception.
    fs::write(
        app_dir.join("pkg.toml"),
        ManifestBuilder::new("app", "0.1.0")
            .level(2)
            .license("MIT")
            .owner("team@example.com")
            .description("App consuming local registry.")
            .raw_section(&format!(
                "[registries]\nlocal = \"{}\"\n\n[dependencies]\nbell = {{ version = \"1.0.0\", registry = \"local\" }}\n\n[licenses]\nallow = [\"MIT\"]",
                reg_dir.display()
            ))
            .build_toml(),
    )
    .unwrap();
    fs::write(
        app_dir.join("main.prpl"),
        "use `bell`\n\nprint(bell.chime(41))\n",
    )
    .unwrap();

    let lock_out = Command::new(prpl_bin())
        .current_dir(&app_dir)
        .arg("lock")
        .output()
        .unwrap();
    assert!(
        lock_out.status.success(),
        "prpl lock failed:\n{}",
        String::from_utf8_lossy(&lock_out.stderr)
    );

    let run_out = Command::new(prpl_bin())
        .current_dir(&app_dir)
        .args(["run", "--vm", "main.prpl"])
        .output()
        .unwrap();
    assert!(
        run_out.status.success(),
        "prpl run failed:\n{}",
        String::from_utf8_lossy(&run_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_out.stdout).trim(), "42");

    // Security A: tampering with artifact.tar.gz in registry fails closed on fresh prpl lock.
    let artifact = reg_dir.join("bell/1.0.0/artifact.tar.gz");
    let mut bytes = fs::read(&artifact).unwrap();
    bytes[0] ^= 0xFF;
    fs::write(&artifact, &bytes).unwrap();
    let app_tamper = ws.path().join("app_tamper");
    fs::create_dir_all(&app_tamper).unwrap();
    fs::copy(app_dir.join("pkg.toml"), app_tamper.join("pkg.toml")).unwrap();
    fs::copy(app_dir.join("main.prpl"), app_tamper.join("main.prpl")).unwrap();
    let tamper_lock = Command::new(prpl_bin())
        .current_dir(&app_tamper)
        .arg("lock")
        .output()
        .unwrap();
    assert!(
        !tamper_lock.status.success(),
        "tampered registry artifact must fail closed"
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&tamper_lock.stdout),
        String::from_utf8_lossy(&tamper_lock.stderr)
    );
    assert!(
        combined.contains("E033"),
        "expected E033 on tampered artifact, got:\n{combined}"
    );
}

#[test]
fn security_c_and_private_registry_secret_rejection_e2e() {
    let ws = tempfile::tempdir().unwrap();

    // Security C: taint = "off" at Level 3 rejected fail-closed.
    let l3_dir = ws.path().join("l3");
    fs::create_dir_all(&l3_dir).unwrap();
    fs::write(
        l3_dir.join("pkg.toml"),
        ManifestBuilder::new("l3app", "0.1.0")
            .level(3)
            .license("MIT")
            .owner("team@example.com")
            .description("Level 3 taint policy check.")
            .raw_section("[compliance]\ntaint = \"off\"")
            .build_toml(),
    )
    .unwrap();
    fs::write(l3_dir.join("main.prpl"), "print(1)\n").unwrap();
    let out = Command::new(prpl_bin())
        .current_dir(&l3_dir)
        .args(["check", "main.prpl"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "Level 3 taint = off must fail");

    // Task 15.8: raw token in [registries.corp].token_env rejected fail-closed.
    let priv_dir = ws.path().join("priv");
    fs::create_dir_all(&priv_dir).unwrap();
    fs::write(
        priv_dir.join("pkg.toml"),
        ManifestBuilder::new("privapp", "0.1.0")
            .level(2)
            .license("MIT")
            .owner("team@example.com")
            .description("Private registry secret check.")
            .raw_section(
                "[registries.corp]\nurl = \"https://pkg.corp.internal\"\nscope = \"@corp\"\ntoken_env = \"ghp_leaked_raw_token\"",
            )
            .build_toml(),
    )
    .unwrap();
    fs::write(priv_dir.join("main.prpl"), "print(1)\n").unwrap();
    let priv_out = Command::new(prpl_bin())
        .current_dir(&priv_dir)
        .args(["check", "main.prpl"])
        .output()
        .unwrap();
    assert!(
        !priv_out.status.success(),
        "raw token in [registries.corp].token_env must fail"
    );
}
