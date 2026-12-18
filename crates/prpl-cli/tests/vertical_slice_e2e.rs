//! End-to-end tests for the Day 1–2 compiled native `prpl` CLI vertical slice.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn prpl_bin() -> std::ffi::OsString {
    std::env::var_os(prpl_constants::env::BIN).unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into())
}

#[test]
fn e2e_native_run_matches_p0_adults_example() {
    let root = repo_root();
    let example = root.join("tests/language/examples/01_adults.prpl");
    let out = Command::new(prpl_bin())
        .arg("run")
        .arg(&example)
        .output()
        .expect("run prpl");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let expected = "\
Ada from London is an adult
Chen from Taipei is an adult
2 adults out of 4 people
";
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
}

#[test]
fn e2e_build_standalone_native_binary() {
    let root = repo_root();
    let example = root.join("tests/language/examples/01_adults.prpl");
    let dir = tempfile::tempdir().expect("tempdir");
    let out_bin = dir.path().join("adults_bin");

    let build = Command::new(prpl_bin())
        .args(["build", &example.display().to_string(), "-o"])
        .arg(&out_bin)
        .output()
        .expect("build prpl");
    assert!(
        build.status.success(),
        "build stderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(out_bin.exists());

    let run = Command::new(&out_bin)
        .current_dir(root.join("tests/language/examples"))
        .output()
        .expect("exec compiled binary");
    assert!(run.status.success());
    let expected = "\
Ada from London is an adult
Chen from Taipei is an adult
2 adults out of 4 people
";
    assert_eq!(String::from_utf8_lossy(&run.stdout), expected);
}

#[test]
fn e2e_check_json_fix_and_fmt() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("sample.prpl");
    std::fs::write(&file, "let x = 1\nx = 2\nprint(x)\n").expect("write");

    let check = Command::new(prpl_bin())
        .args(["check", "--json"])
        .arg(&file)
        .output()
        .expect("check");
    assert_eq!(check.status.code(), Some(3));
    let json = String::from_utf8_lossy(&check.stdout);
    assert!(json.contains("\"code\": \"E003\""));
    assert!(json.contains("let mut x"));

    let fix = Command::new(prpl_bin())
        .arg("fix")
        .arg(&file)
        .output()
        .expect("fix");
    assert!(fix.status.success());

    let fmt_check = Command::new(prpl_bin())
        .args(["fmt", "--check"])
        .arg(&file)
        .output()
        .expect("fmt");
    assert!(fmt_check.status.success());

    // Task 17.2: `prpl fmt <file>` defaults to write-in-place, `--check` fails on messy file, `--stdout` previews.
    let messy_file = dir.path().join("messy.prpl");
    std::fs::write(
        &messy_file,
        "let x=1+2\nlet ys = [1, 2].map((a) => a * 2)\n",
    )
    .unwrap();
    let bad_chk = Command::new(prpl_bin())
        .args(["fmt", "--check"])
        .arg(&messy_file)
        .output()
        .expect("fmt --check");
    assert_eq!(bad_chk.status.code(), Some(1));

    let preview = Command::new(prpl_bin())
        .args(["fmt", "--stdout"])
        .arg(&messy_file)
        .output()
        .expect("fmt --stdout");
    assert!(preview.status.success());
    assert_eq!(
        String::from_utf8_lossy(&preview.stdout),
        "let x = 1 + 2\nlet ys = [1, 2].map(a => a * 2)\n"
    );

    let write_default = Command::new(prpl_bin())
        .arg("fmt")
        .arg(&messy_file)
        .output()
        .expect("fmt default write");
    assert!(write_default.status.success());
    assert_eq!(
        std::fs::read_to_string(&messy_file).unwrap(),
        "let x = 1 + 2\nlet ys = [1, 2].map(a => a * 2)\n"
    );

    let run = Command::new(prpl_bin())
        .arg("run")
        .arg(&file)
        .output()
        .expect("run");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "2\n");
}

#[test]
fn e2e_native_test_runner_passes_doc_tests() {
    let root = repo_root();
    let doc_test = root.join("docs/readme_doc_test.prpl");
    let out = Command::new(prpl_bin())
        .arg("test")
        .arg(&doc_test)
        .output()
        .expect("prpl test");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("PASS compiled native functions"));
    assert!(stdout.contains("PASS native csv validation matches oracle"));
    assert!(stdout.contains("2 passed, 0 failed"));
}

#[test]
fn e2e_doc_readme_check_matches_repository_readme() {
    let root = repo_root();
    let out = Command::new(prpl_bin())
        .current_dir(&root)
        .args(["doc", "--readme", "--check"])
        .output()
        .expect("prpl doc --readme --check");
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn readme_generation_requires_passing_examples_and_repairs_both_outputs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let input = root.join("examples.prpl");
    let readme = root.join("README.md");
    let first_project = root.join("docs/generated/first-project.md");
    let source = "/// A verified value.\n@doc(\"00-readme/value\")\ntest \"value\" {\n    assert(true, \"works\")\n    print(42)\n}\n";
    let run = |check: bool| {
        let mut cmd = Command::new(prpl_bin());
        cmd.current_dir(root).args(["doc", "--readme"]).arg(&input);
        if check {
            cmd.arg("--check");
        }
        cmd.output().unwrap()
    };
    std::fs::write(&input, source).unwrap();
    assert!(run(false).status.success());
    let original = std::fs::read_to_string(&readme).unwrap();
    let fragment = std::fs::read_to_string(&first_project).unwrap();
    assert!(original.contains("```text\n42\n```"));
    assert_eq!(original.matches(&fragment).count(), 1);
    for bad in [source.replace("assert(true", "assert(false"), String::new()] {
        std::fs::write(&input, bad).unwrap();
        assert!(!run(false).status.success());
        assert_eq!(std::fs::read_to_string(&readme).unwrap(), original);
        assert_eq!(std::fs::read_to_string(&first_project).unwrap(), fragment);
    }
    std::fs::write(&input, source.replace("42", "43")).unwrap();
    std::fs::write(&first_project, "outdated").unwrap();
    let drift = run(true);
    assert!(!drift.status.success());
    let errors = String::from_utf8_lossy(&drift.stderr);
    assert!(errors.contains("README.md") && errors.contains("first-project.md"));
    assert!(run(false).status.success());
    assert!(run(true).status.success());
    assert!(
        std::fs::read_to_string(&readme)
            .unwrap()
            .contains("```text\n43\n```")
    );
    assert_eq!(std::fs::read_to_string(&first_project).unwrap(), fragment);
}
