//! Exercise credential policy without changing another test's environment.
use super::*;

#[test]
fn isolated_registry_credentials() {
    const PROFILE: &str = "LLVM_PROFILE_FILE";
    const TOKEN: &str = "synthetic-registry-fixture";
    let key = prpl_constants::env::REGISTRY_TOKEN;
    if std::env::var(key).as_deref() != Ok(TOKEN) {
        let mut child = Command::new(std::env::current_exe().unwrap());
        child.env_clear();
        // Keep the isolated child's coverage in the parent's private profile directory.
        if let Some(path) = std::env::var_os(PROFILE) {
            child.env(PROFILE, path);
        }
        let output = child
            .env(key, TOKEN)
            .args([
                "--exact",
                "fetch::transport_tests::isolated_registry_credentials",
            ])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        return;
    }
    let opts = FetchOptions::default();
    for url in ["http://localhost:9000/packages", "https://packages.invalid"] {
        assert!(
            build_curl_config(url, "local", &opts)
                .unwrap()
                .contains(TOKEN)
        );
    }
    let rejected = build_curl_config("http://localhost.invalid", "remote", &opts).unwrap_err();
    assert_eq!(rejected.code, "E035");
    assert!(!rejected.to_string().contains(TOKEN));
    let auth = AuthEnvConfig {
        token_env: Some(key.into()),
        ..AuthEnvConfig::default()
    };
    let (dir, script, variable) = prepare_git_askpass(Some(&auth)).unwrap();
    assert_eq!(variable, key);
    assert!(!fs::read_to_string(&script).unwrap().contains(TOKEN));
    drop(dir);
    assert!(!script.exists());
}

#[test]
fn git_arguments_reject_controls_and_options() {
    for value in ["", "-x", "origin\nmain"] {
        assert!(validate_safe_git_arg(value, "revision").is_err());
    }
    assert!(validate_safe_git_arg("main", "revision").is_ok());
}

#[test]
fn valid_archive_requires_a_writable_destination() {
    let root = tempfile::tempdir().unwrap();
    let archive = root.path().join("package.tar.gz");
    fs::write(root.path().join("lib.prpl"), "print(1)").unwrap();
    assert!(
        Command::new("tar")
            .current_dir(root.path())
            .args(["-czf", "package.tar.gz", "lib.prpl"])
            .status()
            .unwrap()
            .success()
    );
    let destination = root.path().join("package");
    assert!(extract_registry_tarball("sample", "1.0.0", &archive, &destination).is_err());
    fs::create_dir(&destination).unwrap();
    extract_registry_tarball("sample", "1.0.0", &archive, &destination).unwrap();
    assert_eq!(
        fs::read_to_string(destination.join("lib.prpl")).unwrap(),
        "print(1)"
    );
}
