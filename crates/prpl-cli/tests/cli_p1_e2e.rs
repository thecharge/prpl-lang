//! End-to-end tests for all Phase P1 `prpl` CLI subcommands and exit codes (`Task 5.8`).

use std::fs;
use std::process::Command;
use tempfile::tempdir;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

#[test]
fn callback_parameters_shadow_functions_only_in_their_own_scope() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("callbacks.prpl");
    let program = r"
fn sample(x: int): int { return x + 100 }
fn plus(a: int, b: int): int { return a + b }
fn apply(sample: fn(int, int): int): int { return sample(2, 3) }
fn forward(f: fn(int): int): int { return f(2) }
fn outside(): int { return sample(2) + forward(sample) + forward(x => sample(x)) }
fn invoke(sample: fn(int): int): int { return sample(4) + outside() }
fn adjust(mut x: int): int {
    x = x + 1
    return x
}
fn unmodified(adjust: fn(int): int): int {
    let mut x = 4
    let adjusted = adjust(x)
    return x + adjusted
}
fn main() {
    print(apply(plus))
    print(invoke(x => x * 3))
    print(sample(1))
    print(unmodified(x => x * 3))
}
";
    fs::write(&file, program).unwrap();
    for engine in [
        &["--vm"][..],
        &["--mem-engine", "tree"],
        &["--mem-engine", "slab"],
    ] {
        let run = Command::new(prpl_bin())
            .arg("run")
            .args(engine)
            .arg(&file)
            .output()
            .unwrap();
        assert!(run.status.success(), "{engine:?} {run:?}");
        assert_eq!(
            String::from_utf8_lossy(&run.stdout),
            "5\n318\n101\n16\n",
            "{engine:?}"
        );
    }
    for invalid in ["sample(2)", "sample(2, `oops`)"] {
        fs::write(&file, program.replace("sample(2, 3)", invalid)).unwrap();
        let check = Command::new(prpl_bin())
            .arg("check")
            .arg(&file)
            .output()
            .unwrap();
        assert!(!check.status.success(), "{invalid}");
        let diagnostics = String::from_utf8_lossy(&check.stderr);
        assert!(
            diagnostics.contains("E005") && diagnostics.contains("sample"),
            "{diagnostics}"
        );
    }
}

#[test]
fn native_tests_report_link_errors_and_recover_after_repair() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("unlinked_test.prpl");
    let check = |definition: &str| {
        fs::write(
            &file,
            format!(
                "{definition}\ntest `link` {{ assert(missing_prpl_fixture(7) == 7, `fixture`) }}\n"
            ),
        )
        .unwrap();
        Command::new(prpl_bin())
            .args(["test", "--level", "3"])
            .arg(&file)
            .output()
            .unwrap()
    };
    let failed =
        check("@allow_unsafe(`unlinked fixture`)\nextern fn missing_prpl_fixture(count: int): int");
    let reason = format!(
        "{}{}",
        String::from_utf8_lossy(&failed.stdout),
        String::from_utf8_lossy(&failed.stderr)
    );
    assert_eq!(failed.status.code(), Some(1), "{reason}");
    assert!(
        reason.contains("missing_prpl_fixture") && !reason.contains("differ between tree and slab"),
        "{reason}"
    );
    let repaired = check("fn missing_prpl_fixture(count: int): int { return count }");
    assert!(repaired.status.success(), "{repaired:?}");
}

#[test]
fn or_return_leaves_the_correct_program_test_or_function() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("entry.prpl");
    let program = r"
fn get(ok: bool): int? {
    if ok { return 7 }
    return null
}
fn helper(): int {
    let x = get(false) or return 31
    return x
}
fn main() { print(999) }
let good = get(true) or return
print(good)
print(helper())
let absent = get(false) or return
print(888)
";
    let cases = r"
fn maybe(ok: bool): int? {
    if ok { return 7 }
    return null
}
test `absent` {
    let v = maybe(false) or return
    assert(false, `unreachable`)
}
test `present` {
    let v = maybe(true) or return
    assert(v == 7, `value`)
}
";
    for (command, source) in [("run", program), ("test", cases)] {
        fs::write(&file, source).unwrap();
        for vm in [true, false] {
            let mut cmd = Command::new(prpl_bin());
            cmd.arg(command);
            if vm {
                cmd.arg("--vm");
            }
            let out = cmd.arg(&file).output().unwrap();
            assert!(out.status.success(), "{out:?}");
            let output = String::from_utf8_lossy(&out.stdout);
            if command == "run" {
                assert_eq!(output, "7\n31\n");
            } else {
                assert!(output.contains("2 passed, 0 failed"), "{output}");
            }
        }
    }
}

#[test]
fn cli_p1_run_vm_exit_codes_and_analysis_commands() {
    let dir = tempdir().unwrap();

    // Exit 0 on VM
    let ok_file = dir.path().join("ok.prpl");
    fs::write(
        &ok_file,
        "fn dbl(x: int): int {\n    return x * 2\n}\nprint(dbl(21))\n",
    )
    .unwrap();
    let run_ok = Command::new(prpl_bin())
        .args(["run", "--vm", ok_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(run_ok.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&run_ok.stdout), "42\n");

    // Exit 1 on `exit "stop"`
    let exit_file = dir.path().join("exit1.prpl");
    fs::write(&exit_file, "exit `bye`\n").unwrap();
    let run_exit = Command::new(prpl_bin())
        .args(["run", "--vm", exit_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(run_exit.status.code(), Some(1));

    // Exit 2 on runtime fault (F001 assert)
    let fault_file = dir.path().join("fault.prpl");
    fs::write(&fault_file, "assert(false, `boom`)\n").unwrap();
    let run_fault = Command::new(prpl_bin())
        .args(["run", "--vm", fault_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(run_fault.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&run_fault.stderr).contains("F001"));

    // Exit 3 on syntax/check error
    let bad_file = dir.path().join("bad.prpl");
    fs::write(&bad_file, "let x = \n").unwrap();
    let check_bad = Command::new(prpl_bin())
        .args(["check", "--json", bad_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(check_bad.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&check_bad.stdout).contains("E001"));

    // ast --json, sec, shake, profile --slots
    let ast_out = Command::new(prpl_bin())
        .args(["ast", "--json", ok_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(ast_out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&ast_out.stdout).contains("\"dbl\""));

    let sec_out = Command::new(prpl_bin())
        .args(["sec", ok_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(sec_out.status.code(), Some(0));

    let shake_out = Command::new(prpl_bin())
        .args(["shake", ok_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(shake_out.status.code(), Some(0));

    let prof_out = Command::new(prpl_bin())
        .args(["profile", "--slots", ok_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(prof_out.status.code(), Some(0));
    let prof_text = String::from_utf8_lossy(&prof_out.stdout);
    assert!(prof_text.contains("region peak:"));
    assert!(prof_text.contains("EMPTY="));
}

fn check_lock_recovery(dir: &std::path::Path) {
    // The four-character placeholder cannot be the package's API digest.
    let path = dir.join("prpl.lock");
    let stale = fs::read(&path).unwrap();
    let rejected = Command::new(prpl_bin())
        .args(["lock", "--check", dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(rejected.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("E033"));
    assert_eq!(fs::read(&path).unwrap(), stale);
    let refreshed = Command::new(prpl_bin())
        .args(["lock", dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(refreshed.status.code(), Some(0));
    assert_ne!(fs::read(&path).unwrap(), stale);
    let lock_out = Command::new(prpl_bin())
        .args(["lock", "--check", dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(lock_out.status.code(), Some(0));
}

#[test]
fn cli_p1_test_mutate_fuzz_version_lock_and_completions() {
    let dir = tempdir().unwrap();

    let test_file = dir.path().join("math_test.prpl");
    fs::write(
        &test_file,
        "fn add(a: int, b: int): int {\n    return a + b\n}\ntest `adds` {\n    assert(add(2, 3) == 5, `ok`)\n}\n",
    )
    .unwrap();

    let t_out = Command::new(prpl_bin())
        .args(["test", "--vm", "--coverage", test_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(t_out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&t_out.stdout).contains("coverage:"));

    let m_out = Command::new(prpl_bin())
        .args(["mutate", test_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(m_out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&m_out.stdout).contains("killed"));

    let f_out = Command::new(prpl_bin())
        .args(["test", "--fuzz", test_file.to_str().unwrap()])
        .output()
        .unwrap();
    // Type-driven fuzzer catches i64::MAX + i64::MAX -> F002 overflow!
    assert_eq!(f_out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&f_out.stderr).contains("F002"));

    let safe_file = dir.path().join("safe.prpl");
    fs::write(
        &safe_file,
        "fn is_even(x: int): bool {\n    return x % 2 == 0\n}\n",
    )
    .unwrap();
    let f_safe = Command::new(prpl_bin())
        .args(["test", "--fuzz", safe_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(f_safe.status.code(), Some(0));

    // pkg.toml + prpl.lock + version --json + lock --check
    fs::write(dir.path().join("LICENSE"), "MIT License\n").unwrap();
    fs::write(
        dir.path().join("pkg.toml"),
        include_str!("fixtures/manifests/publish-metadata.toml"),
    )
    .unwrap();
    fs::write(
        dir.path().join("prpl.lock"),
        "lockfile_version = 1\nprpl_toolchain = \">=0.1.0\"\n\n[[root]]\nname = \"demo\"\nversion = \"1.2.3\"\napi_sha256 = \"0000\"\n",
    )
    .unwrap();

    let ver_out = Command::new(prpl_bin())
        .args(["version", "--json", dir.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(ver_out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&ver_out.stdout).contains("\"1.2.3\""));

    check_lock_recovery(dir.path());

    // Shell completions for bash, zsh, fish, powershell
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let comp = Command::new(prpl_bin())
            .args(["completions", shell])
            .output()
            .unwrap();
        assert_eq!(comp.status.code(), Some(0), "failed shell {shell}");
        assert!(!comp.stdout.is_empty());
    }
}

#[test]
fn cli_build_enforces_soundness_bundles_local_modules_and_help_lists_repl() {
    let dir = tempfile::tempdir().unwrap();

    // 1. `prpl build` must reject soundness E005 type mismatch
    let bad_file = dir.path().join("bad_type.prpl");
    fs::write(&bad_file, "let x: int = `not_an_int`\nprint(x)\n").unwrap();
    let bad_out = Command::new(prpl_bin())
        .args(["build", "--emit-c", bad_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(bad_out.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&bad_out.stderr).contains("E005"),
        "stderr={}",
        String::from_utf8_lossy(&bad_out.stderr)
    );

    // 2. `prpl build` must bundle local package modules referenced via `use ./helper`
    fs::create_dir_all(dir.path().join("helper")).unwrap();
    fs::write(
        dir.path().join("helper/helper.prpl"),
        "export fn add_ten(n: int): int {\n    return n + 10\n}\n",
    )
    .unwrap();
    let main_file = dir.path().join("main.prpl");
    fs::write(&main_file, "use `./helper`\nprint(helper.add_ten(32))\n").unwrap();
    let c_out = dir.path().join("main.c");
    let ok_out = Command::new(prpl_bin())
        .args([
            "build",
            "--level",
            "2",
            "--emit-c",
            main_file.to_str().unwrap(),
            "-o",
            c_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        ok_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    let emitted = fs::read_to_string(&c_out).unwrap();
    assert!(emitted.contains("add_ten"), "emitted C missing bundled fn");

    // 3. `prpl --help` and `prpl help --man` must list `repl` and `resume`
    let help = Command::new(prpl_bin()).arg("--help").output().unwrap();
    let help_s = String::from_utf8_lossy(&help.stdout);
    assert!(help_s.contains("prpl repl"));
    assert!(help_s.contains("prpl resume"));

    let man = Command::new(prpl_bin())
        .args(["help", "--man"])
        .output()
        .unwrap();
    let man_s = String::from_utf8_lossy(&man.stdout);
    assert!(man_s.contains("repl"));
    assert!(man_s.contains("resume"));
}

#[test]
fn cli_build_gpu_backend_and_reject_unknown_backend() {
    let dir = tempfile::tempdir().unwrap();
    let saxpy_file = dir.path().join("saxpy.prpl");
    fs::write(
        &saxpy_file,
        "use `std/gpu`\n@gpu\n@allow_mutation(`writes output buffer`)\nfn saxpy(i: u32, a: f32, x: f32[], mut y: f32[]) {\n    y[i] = a * x[i] + y[i]\n}\n",
    )
    .unwrap();

    // 1. Emit SPIR-V binary via `prpl build --backend gpu`
    let spv_out = dir.path().join("saxpy.spv");
    let spv_res = Command::new(prpl_bin())
        .args([
            "build",
            "--level",
            "3",
            "--backend",
            "gpu",
            saxpy_file.to_str().unwrap(),
            "-o",
            spv_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        spv_res.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&spv_res.stderr)
    );
    let spv_bytes = fs::read(&spv_out).unwrap();
    assert!(spv_bytes.len() >= 20);
    assert_eq!(&spv_bytes[0..4], &0x0723_0203_u32.to_le_bytes());

    // 2. Emit PTX via `prpl build --backend gpu --gpu-format ptx`
    let ptx_out = dir.path().join("saxpy.ptx");
    let ptx_res = Command::new(prpl_bin())
        .args([
            "build",
            "--level",
            "3",
            "--backend",
            "gpu",
            "--gpu-format",
            "ptx",
            saxpy_file.to_str().unwrap(),
            "-o",
            ptx_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        ptx_res.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&ptx_res.stderr)
    );
    let ptx_text = fs::read_to_string(&ptx_out).unwrap();
    assert!(ptx_text.contains(".reqntid 64, 1, 1"));
    assert!(ptx_text.contains("mad.lo.u32 %gid, %block, %width, %thread;"));
    assert!(ptx_text.starts_with(".version 7.0\n.target sm_52\n.address_size 64\n"));
    let report = String::from_utf8(ptx_res.stdout).unwrap();
    assert!(report.contains("PTX 7.0"));
    assert!(report.contains("target=sm_52, entry=saxpy"));

    // 3. Reject unknown `--backend` values cleanly (exit 3)
    let bad_res = Command::new(prpl_bin())
        .args([
            "build",
            "--level",
            "3",
            "--backend",
            "bogus_backend",
            saxpy_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(bad_res.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&bad_res.stderr).contains("Unsupported --backend"),
        "stderr={}",
        String::from_utf8_lossy(&bad_res.stderr)
    );
}

#[test]
fn run_forwards_arguments_without_interpreting_flags_after_the_delimiter() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("arguments.prpl");
    std::fs::write(
        &program,
        "fn main(args: text[]): int {\nfor arg in args { print(`[{arg}]`) }\nreturn 0\n}",
    )
    .unwrap();
    for mode in ["--optimize", "--vm"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(["run", mode])
            .arg(&program)
            .args([
                "legacy",
                "--level",
                "2",
                "--tree-shake",
                "--",
                "--vm",
                "--level",
                "invalid",
                "",
                "--",
                "--optimize",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "[legacy]\n[--vm]\n[--level]\n[invalid]\n[]\n[--]\n[--optimize]\n"
        );
    }
    let early_delimiter = std::process::Command::new(env!("CARGO_BIN_EXE_prpl"))
        .args(["run", "--vm", "--"])
        .arg(&program)
        .args(["--optimize", ""])
        .output()
        .unwrap();
    assert!(early_delimiter.status.success());
    assert_eq!(
        String::from_utf8_lossy(&early_delimiter.stdout),
        "[--optimize]\n[]\n"
    );
    let incompatible = std::process::Command::new(env!("CARGO_BIN_EXE_prpl"))
        .args(["run", "--vm", "--optimize"])
        .arg(&program)
        .output()
        .unwrap();
    assert_eq!(incompatible.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&incompatible.stderr)
            .contains("--optimize requires a compiled backend")
    );
}

#[test]
fn vm_sandbox_setting_controls_visibility_of_a_test_environment_variable() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("environment.prpl");
    std::fs::write(
        &program,
        "let label = env(`PRPL_TEST_RUN_LABEL`) or `private`\nprint(label)",
    )
    .unwrap();
    for (setting, expected) in [(Some("1"), "private"), (Some("0"), "demo"), (None, "demo")] {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_prpl"));
        command
            .args(["run", "--vm"])
            .arg(&program)
            .args(["--", "--sandbox"])
            .env("PRPL_TEST_RUN_LABEL", "demo")
            .env_remove("PRPL_VM_SANDBOX");
        if let Some(value) = setting {
            command.env("PRPL_VM_SANDBOX", value);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim_end(), expected);
    }
}
