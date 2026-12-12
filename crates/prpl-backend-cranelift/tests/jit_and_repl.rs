//! E2E parity tests for `prpl-backend-cranelift` Tier-1 JIT & `prpl repl` (`Task 11.4`).
//!
//! Verifies:
//! 1. Real Cranelift native host machine-code generation & execution (`square`, `fib`, `sum_up`)
//! 2. Hot-function tier-up from `prpl-vm` producing verified CLIF IR & native ELF bytes
//! 3. 100% runnable conformance suite parity (`58/58` `VM == Cranelift JIT`)
//! 4. Interactive multi-line `ReplSession` and real `prpl repl` CLI stdin/stdout E2E

use prpl_backend::BackendAdapter;
use prpl_backend_cranelift::{
    CraneliftJitBackend, ReplSession, TierUpJitEngine, compile_module_with_cranelift,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_pkg::bundle_package_program_with_registry;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::tempdir;

#[test]
fn cranelift_compiles_real_native_machine_code_and_executes_with_vm_parity() {
    let src = r#"
fn square(n: int): int {
    return n * n
}
fn fib(n: int): int {
    if n <= 1 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}
fn sum_up(limit: int): int {
    let mut acc = 0
    for i in 1..limit {
        acc += i
    }
    return acc
}
print("{square(9)} {fib(10)} {sum_up(101)}")
"#;
    let parsed = parse(src, "native_clif.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "native_clif.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let artifact = compile_module_with_cranelift(&pir).expect("cranelift compile");
    assert_eq!(artifact.compiled_functions, vec!["square", "fib", "sum_up"]);
    assert!(
        artifact.clif_ir.contains("sadd_overflow") || artifact.clif_ir.contains("smul_overflow")
    );
    assert!(artifact.object_bytes.len() > 256);

    // Link real Cranelift-emitted native ELF object with a tiny C driver and run on host CPU
    let dir = tempdir().expect("tmp");
    let obj_path = dir.path().join("clif_funcs.o");
    let c_path = dir.path().join("driver.c");
    let bin_path = dir.path().join("run_clif");
    fs::write(&obj_path, &artifact.object_bytes).expect("write elf obj");
    fs::write(
        &c_path,
        "#include <stdint.h>\n#include <stdio.h>\n\
         extern int64_t prpl_jit_square(int64_t);\n\
         extern int64_t prpl_jit_fib(int64_t);\n\
         extern int64_t prpl_jit_sum_up(int64_t);\n\
         int main(void) {\n\
           printf(\"%lld %lld %lld\\n\", (long long)prpl_jit_square(9), (long long)prpl_jit_fib(10), (long long)prpl_jit_sum_up(101));\n\
           return 0;\n\
         }\n",
    )
    .expect("write driver");

    let link = Command::new("zig")
        .args(["cc", "-std=c11"])
        .arg(&c_path)
        .arg(&obj_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .expect("link cranelift obj");
    assert!(
        link.status.success(),
        "link failed: {}",
        String::from_utf8_lossy(&link.stderr)
    );

    let exec = Command::new(&bin_path)
        .output()
        .expect("exec cranelift native");
    assert!(exec.status.success());
    let vm = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(String::from_utf8_lossy(&exec.stdout), vm.stdout);
    assert_eq!(vm.stdout, "81 55 5050\n");
}

#[test]
fn cranelift_jit_tiers_up_hot_functions_and_matches_vm_byte_for_byte() {
    let src = r#"
fn square(n: int): int {
    return n * n
}

let mut sum = 0
for i in 1..11 {
    sum += square(i)
}
assert(sum == 385, "sum of squares 1..10 is 385")
print("jit_sum={sum}")
"#;
    let parsed = parse(src, "jit.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "jit.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let clif = CraneliftJitBackend.emit(&pir).expect("emit clif");
    assert!(clif.contains("smul_overflow"));

    let mut engine = TierUpJitEngine::new(3);
    let jit = engine.run_module(&pir).expect("run jit");
    let vm = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(jit.stdout, vm.stdout);
    assert_eq!(jit.stdout, "jit_sum=385\n");
    assert_eq!(jit.total_calls, 10);
    assert!(jit.tiered_up_fns.contains(&"square".to_owned()));
    assert!(jit.native_code_bytes > 200);
    assert!(engine.clif_ir_for("square").is_some());
}

fn collect_prpl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect_prpl_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("prpl") {
            out.push(p);
        }
    }
}

fn parse_header_val(src: &str, key: &str) -> Option<String> {
    let prefix = format!("// {key}:");
    src.lines().find_map(|l| {
        l.trim()
            .strip_prefix(&prefix)
            .map(|rest| rest.trim().to_owned())
    })
}

#[test]
fn task_11_4_all_58_conformance_cases_match_vm_on_cranelift_tier_up() {
    let conf_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../prototype/PRPL-Draft-6-E2E-v7/PRPL/conformance")
        .canonicalize()
        .expect("conformance dir");
    let reg_dir = conf_root.join("registry");
    let mut all_files = Vec::new();
    collect_prpl_files(&conf_root.join("cases"), &mut all_files);
    collect_prpl_files(&conf_root.join("pkgs"), &mut all_files);

    let mut verified = 0usize;
    let mut engine = TierUpJitEngine::new(2);
    for path in all_files {
        let src = fs::read_to_string(&path).expect("read case");
        let cmd = parse_header_val(&src, "command").unwrap_or_else(|| "run".to_owned());
        if !src.starts_with("// covers:")
            || cmd != "run"
            || parse_header_val(&src, "expect-error").is_some()
        {
            continue;
        }
        let work_dir = path.parent().unwrap();
        let rel = path.strip_prefix(&conf_root).unwrap().display().to_string();
        let parsed = parse(&src, &rel);
        let bundled = bundle_package_program_with_registry(
            &parsed.program,
            work_dir,
            Some(&path),
            Some(&reg_dir),
        );
        let checked = check_program(&bundled, &rel);
        let pir = lower_program(&bundled, &checked);

        let mut failed_stages = BTreeSet::new();
        if let Some(st) = parse_header_val(&src, "args").and_then(|a| {
            let toks: Vec<&str> = a.split_whitespace().collect();
            toks.windows(2)
                .find_map(|w| (w[0] == "--fail-stage").then(|| w[1].to_owned()))
        }) {
            failed_stages.insert(st);
        }
        let cfg = VmConfig {
            base_dir: work_dir.to_path_buf(),
            registry_dir: Some(reg_dir.clone()),
            failed_stages,
            ..VmConfig::default()
        };
        let vm = run_program(&parsed.program, &cfg);
        let jit = engine
            .run_program_with_tier_up(&parsed.program, &pir, &cfg)
            .unwrap_or_else(|e| panic!("cranelift tier-up failed on {rel}: {e}"));
        assert_eq!(jit.exit_code, vm.exit_code, "exit mismatch on {rel}");
        assert_eq!(jit.stdout, vm.stdout, "stdout mismatch on {rel}");
        verified += 1;
    }
    assert_eq!(verified, 58, "expected all 58 runnable conformance cases");
}

#[test]
fn interactive_repl_supports_multiline_and_tier_up() {
    let mut repl = ReplSession::default();
    assert_eq!(
        repl.eval_line("let x = 20").expect("let"),
        Some(String::new())
    );
    assert_eq!(repl.eval_line("fn add1(n: int): int {").expect("l1"), None);
    assert_eq!(repl.eval_line("    return n + 1").expect("l2"), None);
    assert_eq!(repl.eval_line("}").expect("l3"), Some(String::new()));
    assert_eq!(
        repl.eval_line("add1(x) * 2").expect("eval1"),
        Some("42".to_owned())
    );
    assert_eq!(
        repl.eval_line("add1(41)").expect("eval2"),
        Some("42".to_owned())
    );
    let stats = repl.eval_line(":stats").expect("stats").unwrap();
    assert!(
        stats.contains("history=2") && stats.contains("add1"),
        "{stats}"
    );
    let clif = repl.eval_line(":clif add1").expect("clif").unwrap();
    assert!(clif.contains("sadd_overflow"), "{clif}");
    assert!(
        repl.eval_line(":help")
            .expect("help")
            .unwrap()
            .contains(":clif")
    );
    assert!(
        repl.eval_line(":reset")
            .expect("reset")
            .unwrap()
            .contains("cleared")
    );
}

#[test]
fn interactive_repl_enforces_soundness_and_cli_pipe() {
    let mut repl = ReplSession::default();
    // Soundness checks (`E005`) and `use` declarations must work inside REPL.
    let bad_err = repl
        .eval_line("let bad: int = \"not_an_int\"")
        .expect_err("REPL must enforce soundness E005 on let mismatch");
    assert!(bad_err.contains("E005"), "expected E005, got {bad_err}");
    assert_eq!(
        repl.eval_line("use \"std/text\"")
            .expect("use decl in repl"),
        Some(String::new())
    );
    assert_eq!(
        repl.eval_line("text.upper(\"prpl\")")
            .expect("call std/text"),
        Some("PRPL".to_owned())
    );

    // Real `prpl repl` CLI E2E over stdin/stdout pipe
    let prpl_bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/prpl");
    if prpl_bin.exists() {
        let mut child = Command::new(&prpl_bin)
            .arg("repl")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn prpl repl");
        {
            let mut stdin = child.stdin.take().unwrap();
            writeln!(stdin, "let k = 7").unwrap();
            writeln!(stdin, "fn triple(v: int): int {{").unwrap();
            writeln!(stdin, "    return v * 3").unwrap();
            writeln!(stdin, "}}").unwrap();
            writeln!(stdin, "triple(k)").unwrap();
            writeln!(stdin, ":quit").unwrap();
        }
        let out = child.wait_with_output().expect("wait repl");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "21");
    }
}

#[test]
fn repl_ignores_brackets_in_strings_and_comments_and_tracks_multiline_lists() {
    let mut repl = ReplSession::default();
    // Braces/brackets inside strings and comments must NOT enter multiline mode
    assert_eq!(
        repl.eval_line("let s = \"\\{\" // {")
            .expect("brace in str/comment"),
        Some(String::new())
    );
    assert!(!repl.is_multiline());
    assert_eq!(repl.eval_line("s").expect("read s"), Some("{".to_owned()));
    assert_eq!(
        repl.eval_line("let s2 = \"[(\" // [ ( {")
            .expect("brackets in str/comment"),
        Some(String::new())
    );
    assert!(!repl.is_multiline());
    assert_eq!(
        repl.eval_line("s2").expect("read s2"),
        Some("[(".to_owned())
    );

    // Multi-line list/paren expressions enter multiline mode properly
    assert_eq!(repl.eval_line("let xs = [").expect("open ["), None);
    assert!(repl.is_multiline());
    assert_eq!(repl.eval_line("  10, 20,").expect("mid ["), None);
    assert!(repl.is_multiline());
    assert_eq!(
        repl.eval_line("  30]").expect("close ]"),
        Some(String::new())
    );
    assert!(!repl.is_multiline());
    assert_eq!(
        repl.eval_line("xs[1]").expect("index xs"),
        Some("20".to_owned())
    );
}

#[test]
fn repl_never_replays_side_effects_and_persists_mutations() {
    let mut repl = ReplSession::default();
    // Side effects in `let` initializers must execute ONCE and NEVER replay on later lines
    assert_eq!(repl.eval_line("fn init_once(): int {").expect("fn1"), None);
    assert_eq!(repl.eval_line("    print(\"BOOT\")").expect("fn2"), None);
    assert_eq!(repl.eval_line("    return 41").expect("fn3"), None);
    assert_eq!(repl.eval_line("}").expect("fn4"), Some(String::new()));

    // Prints "BOOT" once on initialization
    assert_eq!(
        repl.eval_line("let v = init_once()").expect("let v"),
        Some("BOOT".to_owned())
    );
    // Subsequent evaluation must NOT print "BOOT" again!
    assert_eq!(repl.eval_line("v + 1").expect("v+1"), Some("42".to_owned()));

    // Mutable top-level bindings persist mutations cleanly across lines
    assert_eq!(
        repl.eval_line("let mut n = 10").expect("let mut n"),
        Some(String::new())
    );
    assert_eq!(
        repl.eval_line("n += 5").expect("n += 5"),
        Some(String::new())
    );
    assert_eq!(repl.eval_line("n").expect("read n"), Some("15".to_owned()));
}
