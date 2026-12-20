//! End-to-end differential VM, C11, LLVM, and Embedded tests for string interpolation
//! format specifiers (`{x:.2}`, `{n:04x}`, `{n:08b}`, `{s:>8}`) and `std/text` escaping helpers.

use std::process::Command;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn run_prpl(source: &str, mode: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .arg("run")
        .args(mode)
        .arg(&file)
        .output()
        .expect("run prpl");
    assert!(
        out.status.success(),
        "prpl run {:?} failed:\nstdout:\n{}\nstderr:\n{}",
        mode,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8(out.stdout).expect("utf8 stdout")
}

fn verify_llvm_and_embedded(program: &str, expected: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("fmt_llvm");
    std::fs::write(&file, program).expect("write prpl");
    let build_llvm = Command::new(prpl_bin())
        .args(["build", "--backend", "llvm"])
        .arg(&file)
        .arg("-o")
        .arg(&llvm_bin)
        .output()
        .expect("build llvm");
    assert!(
        build_llvm.status.success(),
        "LLVM build failed:\n{}",
        String::from_utf8_lossy(&build_llvm.stderr)
    );
    let llvm_run = Command::new(&llvm_bin).output().expect("run llvm bin");
    assert!(llvm_run.status.success(), "LLVM binary failed");
    assert_eq!(
        String::from_utf8(llvm_run.stdout).expect("utf8"),
        expected,
        "LLVM output mismatch"
    );

    let build_emb = Command::new(prpl_bin())
        .args(["build", "--profile", "embedded", "--emit-c"])
        .arg(&file)
        .output()
        .expect("build embedded emit-c");
    assert!(
        build_emb.status.success(),
        "Embedded emit-c failed:\n{}",
        String::from_utf8_lossy(&build_emb.stderr)
    );
    let emitted = String::from_utf8(build_emb.stdout).expect("utf8 embedded c");
    assert!(emitted.contains("pv_format_with_spec"));
}

#[test]
fn format_specifiers_and_text_escaping_match_across_all_backends() {
    let program = r#"
use "std/text"

fn main() {
    let pi = 3.14159
    let n = 42
    let neg = -7
    let tag = "ok"
    print("{pi:.2}|{n:04x}|{n:X}|{n:08b}|{n:o}|{neg:04d}|[{tag:>5}]|[{tag:^6}]")
    print(text.fmt(12.5, ".3f"))
    print(text.url_encode("hello world/a+b=1"))
    print(text.shell_escape("it's safe"))
    print(text.regex_escape("a+b*(c)?[0]"))
}
"#;
    let expected = "\
3.14|002a|2A|00101010|52|-007|[   ok]|[  ok  ]
12.500
hello%20world%2Fa%2Bb%3D1
'it'\\''s safe'
a\\+b\\*\\(c\\)\\?\\[0\\]
";
    assert_eq!(run_prpl(program, &["--vm"]), expected, "VM output mismatch");
    assert_eq!(run_prpl(program, &[]), expected, "C11 output mismatch");
    verify_llvm_and_embedded(program, expected);
}
