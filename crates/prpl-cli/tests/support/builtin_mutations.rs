//! Seed faults in generated runtime helpers. Compilation failures never count as kills.
use super::CASES;
use prpl_test_support::TempWorkspace;
use std::path::Path;
use std::process::{Command, Output};

fn cli() -> std::ffi::OsString {
    std::env::var_os(prpl_constants::env::BIN).unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into())
}

fn compile_and_run(work: &TempWorkspace, source: &str) -> Output {
    work.write_file("program.c", source);
    let build = Command::new("gcc")
        .current_dir(work.path())
        .args([
            "-std=c11",
            "-O0",
            "program.c",
            "-lm",
            "-pthread",
            "-o",
            "program",
        ])
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    Command::new("timeout")
        .current_dir(work.path())
        .env(prpl_constants::env::EXAMPLE, "sample")
        .args(["5s", "./program"])
        .output()
        .unwrap()
}

#[test]
fn runtime_families_detect_constant_return_mutants() {
    for name in [
        "div",
        "byte_len",
        "crc32",
        "matmul",
        "sort",
        "fill",
        "is_ok",
        "env",
        "now_ms",
        "alloc_bytes",
        "read",
    ] {
        let work = TempWorkspace::new("builtin-mutation");
        let fixture =
            std::fs::read_to_string(Path::new(CASES).join(format!("{name}.prpl"))).unwrap();
        work.write_prpl("main.prpl", &fixture);
        work.write_file("input.txt", "sample");
        let build = Command::new(cli())
            .current_dir(work.path())
            .env(prpl_constants::env::NO_CACHE, "1")
            .args(["build", "--level", "3", "--emit-c", "main.prpl"])
            .output()
            .unwrap();
        assert!(build.status.success(), "{name} {build:?}");
        let mut source = String::from_utf8(build.stdout).unwrap();
        let (signature, fault) = if name == "div" {
            (
                "static inline int64_t prpl_div_i64(int64_t a, int64_t b, int line) {".to_owned(),
                "return -1;",
            )
        } else {
            (
                format!("static prpl_val_t pv_invoke_{name}(const pv_builtin_args *call) {{"),
                "return pv_int(-1);",
            )
        };
        assert_eq!(source.matches(&signature).count(), 1, "{name}");
        let start = source.find(&signature).unwrap() + signature.len();
        let expected = fixture
            .lines()
            .filter_map(|s| s.strip_prefix("// expect: "))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let original = compile_and_run(&work, &source);
        assert!(
            original.status.success() && original.stderr.is_empty(),
            "{name} {original:?}"
        );
        assert_eq!(original.stdout, expected.as_bytes(), "{name}");
        source.insert_str(start, fault);
        let mutant = compile_and_run(&work, &source);
        assert!(
            mutant.status.success() && mutant.stderr.is_empty(),
            "{name} {mutant:?}"
        );
        assert_ne!(mutant.stdout, original.stdout, "surviving mutant: {name}");
    }
}

#[test]
fn solver_rejects_false_obligations_and_accepts_recovery() {
    let work = TempWorkspace::new("builtin-proof");
    for (assertion, success) in [
        ("len([x, x]) == 1", false),
        ("len([x, x]) == 2", true),
        ("x > 0", false),
        ("x >= 0", true),
    ] {
        let source = format!(
            "prove `contract` {{\n    let x: int = any()\n    assume(x >= 0)\n    assert({assertion})\n}}\n"
        );
        work.write_prpl("proof.prpl", &source);
        let result = Command::new(cli())
            .current_dir(work.path())
            .args(["prove", "--level", "3", "proof.prpl"])
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(i32::from(!success)),
            "{result:?}"
        );
        let expected = if success {
            "PROVED contract: 1 obligation"
        } else {
            "Counterexample:"
        };
        assert!(
            String::from_utf8_lossy(&result.stdout).contains(expected),
            "{result:?}"
        );
    }
}
