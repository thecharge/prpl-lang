use super::*;
use std::os::unix::fs::PermissionsExt;
use tempfile::tempdir;

#[test]
fn quickstart_requires_a_passing_test_and_reports_the_actual_program_output() {
    let implementation = "fn value(): int { return 7 }";
    let main = "print(value())";
    assert!(render(implementation, main, "").is_err());
    assert!(
        render(
            implementation,
            main,
            "test `value` { assert(false, `wrong`) }"
        )
        .is_err()
    );
    let page = render(
        implementation,
        main,
        "test `value` { assert(value() == 7, `seven`) }",
    )
    .unwrap();
    assert!(page.contains("```text\n7\n```"));
    assert!(page.contains("PASS value"));
}

#[test]
fn format_commas_formats_boundaries_and_thousands() {
    assert_eq!(format_commas(0), "0");
    assert_eq!(format_commas(9), "9");
    assert_eq!(format_commas(99), "99");
    assert_eq!(format_commas(999), "999");
    assert_eq!(format_commas(1_000), "1,000");
    assert_eq!(format_commas(12_345), "12,345");
    assert_eq!(format_commas(123_456), "123,456");
    assert_eq!(format_commas(1_234_567), "1,234,567");
}

#[test]
fn count_lines_in_dir_walks_nested_dirs_and_filters_extensions() {
    let dir = tempdir().unwrap();
    let nested = dir.path().join("nested/deeper");
    fs::create_dir_all(&nested).unwrap();
    fs::write(dir.path().join("a.rs"), "line1\nline2\n").unwrap();
    fs::write(dir.path().join("ignore.txt"), "skip1\nskip2\nskip3\n").unwrap();
    fs::write(nested.join("b.rs"), "only\n").unwrap();

    let (mut files, mut lines) = (0, 0);
    count_lines_in_dir(dir.path(), &["rs"], &mut files, &mut lines);
    assert_eq!(files, 2);
    assert_eq!(lines, 3);

    let empty = tempdir().unwrap();
    let (mut ef, mut el) = (0, 0);
    count_lines_in_dir(empty.path(), &["rs"], &mut ef, &mut el);
    assert_eq!((ef, el), (0, 0));

    let missing = dir.path().join("does-not-exist");
    let (mut mf, mut ml) = (0, 0);
    count_lines_in_dir(&missing, &["rs"], &mut mf, &mut ml);
    assert_eq!((mf, ml), (0, 0));
}

#[test]
fn locate_repo_root_checks_crates_and_cargo_toml_within_depth_limit() {
    let live = locate_repo_root();
    assert!(live.join("crates").is_dir());
    assert!(live.join("Cargo.toml").is_file());

    let fake = tempdir().unwrap();
    let only_crates = fake.path().join("only_crates");
    fs::create_dir_all(only_crates.join("crates")).unwrap();
    assert_eq!(locate_repo_root_from(only_crates), PathBuf::from("."));

    let only_toml = fake.path().join("only_toml");
    fs::create_dir_all(&only_toml).unwrap();
    fs::write(only_toml.join("Cargo.toml"), "[workspace]\n").unwrap();
    assert_eq!(locate_repo_root_from(only_toml), PathBuf::from("."));

    let root = fake.path().join("repo");
    fs::create_dir_all(root.join("crates")).unwrap();
    fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
    assert_eq!(locate_repo_root_from(root.clone()), root);

    let depth5 = root.join("a/b/c/d/e");
    fs::create_dir_all(&depth5).unwrap();
    assert_eq!(locate_repo_root_from(depth5), root);

    let depth6 = root.join("a/b/c/d/e/f");
    fs::create_dir_all(&depth6).unwrap();
    assert_eq!(locate_repo_root_from(depth6), PathBuf::from("."));

    assert_eq!(
        locate_repo_root_from(PathBuf::from("/")),
        PathBuf::from(".")
    );
}

#[test]
fn compute_repo_footprint_markdown_counts_all_components_and_std_mods() {
    let root = locate_repo_root();
    let (mut c_src_f, mut c_src_l) = (0, 0);
    count_lines_in_dir(
        &root.join("crates/prpl-backend-c11/c_src"),
        &["c", "h"],
        &mut c_src_f,
        &mut c_src_l,
    );
    let (mut rt_f, mut rt_l) = (0, 0);
    count_lines_in_dir(&root.join("runtime/c11"), &["c", "h"], &mut rt_f, &mut rt_l);
    assert!(c_src_f > 0 && rt_f > 0);

    let md = compute_repo_footprint_markdown(42);
    assert!(md.contains("| Standard library modules (`std/*`) | 42 modules | — |"));

    let expected_c_row = format!(
        "| Pure-MIT ISO C11 runtime (`c_src/`, `runtime/c11/`) | {} | {} |",
        format_commas(c_src_f + rt_f),
        format_commas(c_src_l + rt_l),
    );
    assert!(md.contains(&expected_c_row), "missing C11 row in:\n{md}");

    for prefix in [
        "| Rust compiler & tooling (`crates/**/*.rs`) |",
        "| Pure-MIT ISO C11 runtime (`c_src/`, `runtime/c11/`) |",
        "| Shipped PRPL examples (`examples/**/*.prpl`) |",
        "| Conformance & E2E PRPL assets (`assets/prpl/**/*.prpl`) |",
        "| Formal Z3 SMT-LIB proofs (`formal/smt/*.smt2`) |",
    ] {
        let row = md
            .lines()
            .find(|line| line.starts_with(prefix))
            .unwrap_or_else(|| panic!("missing row {prefix} in:\n{md}"));
        let cols: Vec<&str> = row.split('|').map(str::trim).collect();
        let files: usize = cols[2].replace(',', "").parse().unwrap();
        let lines: usize = cols[3].replace(',', "").parse().unwrap();
        assert!(files > 0 && lines > 0, "zero counts in row: {row}");
    }
}

#[test]
fn locate_prpl_cli_checks_exe_sibling_parent_and_target_profiles() {
    let dir = tempdir().unwrap();
    let bin_name = format!("prpl{}", std::env::consts::EXE_SUFFIX);

    let direct = dir.path().join(&bin_name);
    assert_eq!(
        locate_prpl_cli_with(Some(direct.clone()), dir.path()),
        direct
    );

    let sib_dir = dir.path().join("sib");
    fs::create_dir_all(&sib_dir).unwrap();
    let sib_bin = sib_dir.join(&bin_name);
    fs::write(&sib_bin, "").unwrap();
    assert_eq!(
        locate_prpl_cli_with(Some(sib_dir.join("other")), dir.path()),
        sib_bin
    );

    let parent_dir = dir.path().join("par");
    let deps_dir = parent_dir.join("deps");
    fs::create_dir_all(&deps_dir).unwrap();
    let parent_bin = parent_dir.join(&bin_name);
    fs::write(&parent_bin, "").unwrap();
    assert_eq!(
        locate_prpl_cli_with(Some(deps_dir.join("test_bin")), dir.path()),
        parent_bin
    );

    let empty_root = dir.path().join("empty_root");
    fs::create_dir_all(&empty_root).unwrap();
    assert_eq!(
        locate_prpl_cli_with(None, &empty_root),
        PathBuf::from(&bin_name)
    );

    let debug_bin = empty_root.join("target/debug").join(&bin_name);
    fs::create_dir_all(debug_bin.parent().unwrap()).unwrap();
    fs::write(&debug_bin, "").unwrap();
    assert_eq!(locate_prpl_cli_with(None, &empty_root), debug_bin);

    let release_bin = empty_root.join("target/release").join(&bin_name);
    fs::create_dir_all(release_bin.parent().unwrap()).unwrap();
    fs::write(&release_bin, "").unwrap();
    assert_eq!(locate_prpl_cli_with(None, &empty_root), release_bin);

    let cli = locate_prpl_cli();
    assert!(
        cli.is_file()
            || Command::new(&cli)
                .arg("--version")
                .status()
                .is_ok_and(|s| s.success()),
        "expected runnable prpl binary, got {}",
        cli.display()
    );
}

#[test]
fn run_cli_handles_stdout_exit_failure_stderr_and_missing_binary() {
    let dir = tempdir().unwrap();

    let ok = run_cli(Path::new("sh"), dir.path(), &["-c", "printf 'hello-out'"]).unwrap();
    assert_eq!(ok, "hello-out");

    let missing = run_cli(
        Path::new("/nonexistent-prpl-cli-bin"),
        dir.path(),
        &["--version"],
    )
    .unwrap_err();
    assert!(!missing.is_empty());
    assert!(missing[0].message.contains("prpl --version"));

    let stderr_fail = run_cli(
        Path::new("sh"),
        dir.path(),
        &["-c", "echo err-from-stderr >&2; exit 1"],
    )
    .unwrap_err();
    assert!(stderr_fail[0].message.contains("err-from-stderr"));

    let stdout_fail = run_cli(
        Path::new("sh"),
        dir.path(),
        &["-c", "printf '%s%s' 'out-' 'only'; exit 1"],
    )
    .unwrap_err();
    assert!(stdout_fail[0].message.contains("out-only"));

    let warn_only = run_cli(
        Path::new("sh"),
        dir.path(),
        &["-c", "echo unexpected-stderr >&2"],
    )
    .unwrap_err();
    assert!(warn_only[0].message.contains("unexpected-stderr"));
}

#[test]
fn temp_workspace_creates_on_new_errors_on_invalid_prefix_and_removes_on_drop() {
    let ws = TempWorkspace::new("prpl-test-ws").unwrap();
    let created = ws.path().to_path_buf();
    assert!(created.is_dir());
    drop(ws);
    assert!(!created.exists());

    let bad = TempWorkspace::new("bad\0prefix");
    assert!(bad.is_err());
}

fn write_fake_cli(dir: &Path, name: &str, body: &str) -> PathBuf {
    let script = dir.join(name);
    fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut perms = fs::metadata(&script).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&script, perms).unwrap();
    script
}

#[test]
fn verified_agent_loop_renders_live_outputs_and_propagates_step_failures() {
    let (authoring, verify_loop) = verified_agent_loop().unwrap();
    assert!(authoring.contains("prpl sig hello"));
    assert!(!authoring.contains("```text\n\n```"));
    assert!(!verify_loop.contains("```text\n\n```"));
    for needle in [
        "prpl fmt --check",
        "prpl check --json",
        "prpl test --vm --json",
        "prpl prove",
        "prpl sec --json",
    ] {
        assert!(
            verify_loop.contains(needle),
            "missing `{needle}` in verify_loop"
        );
    }

    let dir = tempdir().unwrap();
    for fail_step in ["init", "sig", "fmt", "check", "test", "prove", "sec"] {
        let body = format!(
            "if [ \"$1\" = \"{fail_step}\" ]; then echo 'boom-{fail_step}' >&2; exit 1; fi\n\
             if [ \"$1\" = \"init\" ]; then mkdir -p \"$2\" && printf 'level = 1\\n' > \"$2/pkg.toml\"; fi\n\
             echo 'ok'"
        );
        let cli = write_fake_cli(dir.path(), &format!("fail_{fail_step}.sh"), &body);
        let err = verified_agent_loop_with_cli(&cli).unwrap_err();
        assert!(
            err[0].message.contains(&format!("boom-{fail_step}")),
            "unexpected error for {fail_step}: {:?}",
            err[0]
        );
    }

    let no_manifest = write_fake_cli(dir.path(), "no_manifest.sh", "mkdir -p hello");
    assert!(verified_agent_loop_with_cli(&no_manifest).is_err());

    let dir_manifest = write_fake_cli(dir.path(), "dir_manifest.sh", "mkdir -p hello/pkg.toml");
    assert!(verified_agent_loop_with_cli(&dir_manifest).is_err());

    let ro_manifest = write_fake_cli(
        dir.path(),
        "ro_manifest.sh",
        "mkdir -p hello && printf 'level = 1\\n' > hello/pkg.toml && chmod 444 hello/pkg.toml",
    );
    assert!(verified_agent_loop_with_cli(&ro_manifest).is_err());

    let dir_verify = write_fake_cli(
        dir.path(),
        "dir_verify.sh",
        "mkdir -p hello/verify.prpl && printf 'level = 1\\n' > hello/pkg.toml",
    );
    assert!(verified_agent_loop_with_cli(&dir_verify).is_err());
}
