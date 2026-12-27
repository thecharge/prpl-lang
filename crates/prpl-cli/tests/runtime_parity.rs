//! Replay runtime regressions through the candidate CLI on both engines.

mod support;
use prpl_test_support::TempWorkspace;
use support::check_execution;

#[test]
fn exit_evaluates_its_message_on_both_engines() {
    let cases = [
        ("exit\n", 0, ""),
        ("let missing = null or exit\n", 1, "null\n"),
        ("exit `literal`\n", 1, "literal\n"),
        ("let n = 7\nexit `field {n}`\n", 1, "field 7\n"),
        (
            "let reason = `invalid count`\nexit reason\n",
            1,
            "invalid count\n",
        ),
    ];
    prpl_test_support::case_pool::collect(cases.len(), |index| {
        let (source, status, message) = cases[index];
        let workspace = TempWorkspace::new("exit-expression");
        check_execution(&workspace, source, status, "", message);
    });
}

#[test]
fn each_take_limits_its_own_stream_stage() {
    let source = r"fn numbers(): yield int {
    for n in 1..8 { yield n }
}
let limited = numbers() |> take(2) |> filter(x => x > 2) |> collect()
let filtered = numbers() |> filter(x => x > 2) |> take(2) |> collect()
print(limited)
print(filtered)
for x in numbers() |> take(2) { print(x) }
";
    let workspace = TempWorkspace::new("stream-stage-order");
    workspace.write_manifest(&prpl_test_support::ManifestBuilder::new("limits", "0.1.0").level(2));
    check_execution(&workspace, source, 0, "[]\n[3, 4]\n1\n2\n", "");
}

#[test]
fn integer_power_supports_the_full_nonnegative_exponent_range() {
    let source = r"fn power(base: int, exp: int): int { return base ^ exp }
print(power(-1, 9223372036854775807))
print(power(-1, 4294967296))
print(power(0, 4294967296))
print(power(1, 9223372036854775807))
print(power(-2, 63))
";
    let workspace = TempWorkspace::new("power-boundaries");
    check_execution(
        &workspace,
        source,
        0,
        "-1\n1\n0\n1\n-9223372036854775808\n",
        "",
    );
}

#[test]
fn dynamic_memory_budgets_handle_units_and_overflow() {
    let source = r"use `std/mem`
fn budget(value: text): int {
    return mem.limit(value, () => len(fill(20, 1))) or -1
}
print(budget(`1B`))
print(budget(`1bogus`))
print(budget(`18446744073709551616B`))
print(budget(`18014398509481984KiB`))
print(budget(` 1_024 B `))
";
    let workspace = TempWorkspace::new("dynamic-memory-budget");
    workspace.write_manifest(&prpl_test_support::ManifestBuilder::new("limits", "0.1.0").level(2));
    check_execution(&workspace, source, 0, "-1\n20\n20\n20\n20\n", "");
}

#[test]
fn matrix_shapes_fail_with_source_lines_and_recover() {
    let workspace = TempWorkspace::new("matrix-shapes");
    workspace.write_manifest(&prpl_test_support::ManifestBuilder::new("matrix", "0.1.0").level(2));
    for (input, message) in [
        (
            "matmul([[1, 2]], [[1, 2], [3]])",
            "matmul jagged right matrix",
        ),
        ("matmul([[1], [2, 3]], [[4]])", "matmul jagged left matrix"),
        (
            "matmul([[1]], [[2], [3]])",
            "matmul shape mismatch: (1, 1) vs (2, 1)",
        ),
    ] {
        check_execution(
            &workspace,
            &format!("let one = 1\nprint({input})\n"),
            2,
            "",
            &format!("F009: {message} (line 2)\n"),
        );
    }
    check_execution(
        &workspace,
        "print(matmul([[1, 2]], [[3], [4]]))\n",
        0,
        "[[11.0]]\n",
        "",
    );
}

#[test]
fn native_run_revalidates_its_cache_before_execution() {
    use std::{fs, process::Command};

    let work = tempfile::tempdir().unwrap();
    let cache = work.path().join("cache");
    fs::write(work.path().join("main.prpl"), "print(42)\n").unwrap();
    let run = || {
        let cli = std::env::var_os(prpl_constants::env::BIN)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
        let output = Command::new(cli)
            .args(["run", "main.prpl"])
            .current_dir(work.path())
            .env(prpl_constants::CACHE_DIR_ENV, &cache)
            .env_remove(prpl_constants::env::NO_CACHE)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"42\n");
    };
    run();
    let cached = fs::read_dir(cache.join("cas"))
        .unwrap()
        .map(|file| file.unwrap().path())
        .find(|file| file.extension().is_some_and(|ext| ext == "bin"))
        .unwrap();
    let expected = fs::read(&cached).unwrap();
    fs::write(&cached, b"incomplete build").unwrap();
    run();
    assert_eq!(fs::read(cached).unwrap(), expected);
}

#[test]
fn specialized_text_lengths_count_unicode_scalars_on_both_engines() {
    let workspace = TempWorkspace::new("unicode-text-length");
    let source = concat!(
        "fn count(value: text): int { return len(value) }\n",
        "print(count(`😀é`))\nprint(count(``))\n",
        "print(count(`e\u{301}`))\n",
    );
    check_execution(&workspace, source, 0, "2\n0\n2\n", "");
}

#[test]
fn testing_directories_use_private_roots_and_recover_after_failure() {
    use std::{fs, path::Path, process::Command};

    let workspace = TempWorkspace::new("testing-directories");
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let root = workspace.path().join("private root");
    let binary = workspace.path().join("program");
    workspace.write_prpl(
        "main.prpl",
        r"use `std/testing`
let first_path = testing.tempdir() or exit `cannot create directory`
print(first_path)
print(testing.tempdir() or exit `cannot create directory`)
",
    );
    let build = Command::new(&cli)
        .current_dir(workspace.path())
        .args(["build", "--level", "3", "main.prpl", "-o"])
        .arg(&binary)
        .env(prpl_constants::env::NO_CACHE, "1")
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    for native in [false, true] {
        let run = || {
            let mut command = if native {
                Command::new(&binary)
            } else {
                let mut vm = Command::new(&cli);
                vm.args(["run", "--vm", "--level", "3", "main.prpl"]);
                vm
            };
            command
                .current_dir(workspace.path())
                .env("TMPDIR", &root)
                .output()
                .unwrap()
        };
        fs::write(&root, "preserve").unwrap();
        let failure = run();
        assert_eq!(failure.status.code(), Some(1), "{failure:?}");
        assert_eq!(fs::read_to_string(&root).unwrap(), "preserve");
        fs::remove_file(&root).unwrap();
        fs::create_dir(&root).unwrap();
        let success = run();
        assert!(success.status.success(), "{success:?}");
        let stdout = String::from_utf8(success.stdout).unwrap();
        let paths: Vec<_> = stdout.lines().map(Path::new).collect();
        assert_eq!(paths.len(), 2);
        assert_ne!(paths[0], paths[1]);
        for path in paths {
            assert_eq!(path.parent(), Some(root.as_path()));
            assert!(!path.exists(), "{path:?}");
        }
        fs::remove_dir(&root).unwrap();
    }
}

#[test]
fn file_handles_recover_after_missing_inputs_and_repeated_closes() {
    let workspace = TempWorkspace::new("file-recovery");
    workspace.write_manifest(
        &prpl_test_support::ManifestBuilder::new("handles", "0.1.0")
            .level(3)
            .raw_section("[capabilities]\nfs = \"write\""),
    );
    let source = r"print(is_err(open(`missing.txt`)))
let original = create(`fresh.txt`) or exit `create failed`
close(original)
let current = open(`fresh.txt`) or exit `open failed`
close(original)
close(current)
print(is_ok(open(`fresh.txt`)))
";
    check_execution(&workspace, source, 0, "true\ntrue\n", "");
}

#[test]
fn formatter_usage_never_rewrites_the_directory() {
    let work = TempWorkspace::new("fmt-usage");
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let source = "let x=2\n";
    work.write_prpl("main.prpl", source);
    let read = || std::fs::read_to_string(work.path().join("main.prpl")).unwrap();
    for (arg, code) in [("--help", 0), ("-h", 0), ("--chek", 3), ("main.prpl", 0)] {
        let out = std::process::Command::new(&cli)
            .current_dir(work.path())
            .args(["fmt", arg])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code));
        if arg.starts_with('-') {
            assert_eq!(read(), source);
        } else {
            assert_eq!(read(), "let x = 2\n");
        }
    }
}

#[test]
fn builtin_constraints_respect_user_functions_and_recover() {
    let work = TempWorkspace::new("builtin-shadowing");
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    for bad in [
        "assume(false)",
        "test `invalid` { assume(false) }",
        "upper(7)",
        "1 |> upper()",
        "range(1)",
        "1 |> range()",
        "1 |> filter(x => true)",
        "filter([1], x => x + 1)",
        "filter([1], x => { return })",
        "filter([1], x => { if x > 0 { return true } })",
        "filter([1], x => { let n = 1 })",
        "[1] |> filter(x => x + 1)",
        "map([1], 42)",
        "close(1)",
    ] {
        work.write_prpl("bad.prpl", bad);
        let out = std::process::Command::new(&cli)
            .current_dir(work.path())
            .args(["check", "--level", "3", "bad.prpl"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3), "{bad} {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("E005"),
            "{bad} {out:?}"
        );
    }
    check_execution(
        &work,
        "fn filter(x: int): int { return x + 1 }\nprint(filter(6))\nprint(7 |> filter())\n",
        0,
        "7\n8\n",
        "",
    );
    let callback = r"fn size(): int {
    let xs = filter([1], x => { return x > 0 })
    return len(xs)
}
print(size())
print(filter(`ab`, x => x == `a`))
print(`ab` |> filter(x => x == `b`))";
    check_execution(&work, callback, 0, "1\n[\"a\"]\n[\"b\"]\n", "");
    let source = "fn upper(x: int): int { return x + 1 }\nfn upper(x: text): int { return 12 }\nfn upper(x: int, y: int): int { return x + y }\nprint(upper(7))\nprint(upper(`test`))\nprint(2 |> upper(3))\n";
    check_execution(&work, source, 0, "8\n12\n5\n", "");
}

#[test]
fn denied_environment_reads_use_the_declared_default_without_host_access() {
    let work = TempWorkspace::new("environment-default");
    work.write_manifest(&prpl_test_support::ManifestBuilder::new("defaults", "0.1.0").level(3));
    check_execution(
        &work,
        "print(env(`PATH`) or `isolated`)\n",
        0,
        "isolated\n",
        "",
    );
}

#[test]
fn integer_literals_reject_overflow_and_preserve_signed_endpoints() {
    let work = TempWorkspace::new("literal-limits");
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    for bad in [
        "9223372036854775808",
        "-9223372036854775809",
        "0x10000000000000000",
    ] {
        work.write_prpl("bad.prpl", &format!("print({bad})\n"));
        let out = std::process::Command::new(&cli)
            .current_dir(work.path())
            .args(["check", "bad.prpl"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(3), "{bad} {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("E001"),
            "{bad} {out:?}"
        );
    }
    check_execution(
        &work,
        "print(-9_223_372_036_854_775_808)\nprint(9223372036854775807)\n",
        0,
        "-9223372036854775808\n9223372036854775807\n",
        "",
    );
}

#[test]
fn arithmetic_and_resource_limits_recover_on_both_engines() {
    let work = TempWorkspace::new("builtin-limits");
    for (source, fault) in [
        ("\nprint(div(2, 0))\n", "F004: division by zero (line 2)\n"),
        (
            "\nprint(div(-9223372036854775808, -1))\n",
            "F002: whole-number overflow (line 2)\n",
        ),
        ("print(mean([]))\n", "F004: mean of empty list (line 1)\n"),
    ] {
        check_execution(&work, source, 2, "", fault);
    }
    check_execution(
        &work,
        "print(min([]))\nprint(max([]))\nprint(first([]))\nprint(sort([]))\nprint(div(7, 2))\n",
        0,
        "null\nnull\nnull\n[]\n3\n",
        "",
    );
    work.write_manifest(&prpl_test_support::ManifestBuilder::new("limits", "0.1.0").level(3));
    let source = r"use `std/mem`
print(mem.limit(1, () => len(range(0, 5))) or -1)
print(mem.limit(10000, () => len(range(0, 5))) or -1)
";
    check_execution(&work, source, 0, "-1\n5\n", "");
}

#[test]
fn shadowed_intrinsics_retain_the_user_arity_and_body() {
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let cases = [
        "fn len(): int { return 7 }\nfn call(): int { return len() }\nprint(call())",
        "fn len(xs: int[]): int { return 7 }\nlet data = [1, 2]\nprint(len(data))",
        "fn len(a: text): int { return 7 }\nfn call(): int { return len(`abc`) }\nprint(call())",
        "fn div(n: int): int { return n }\nfn call(): int { return div(7) }\nprint(call())",
        "fn abs(i: int): int { return 7 }\nprint(abs(1))",
        "fn div(a: int, b: int): int { return a + b }\nprint(div(3, 4))",
    ];
    prpl_test_support::case_pool::collect(cases.len(), |index| {
        let source = cases[index];
        let workspace = TempWorkspace::new("shadowed-intrinsics");
        check_execution(&workspace, source, 0, "7\n", "");
        let out = std::process::Command::new(&cli)
            .current_dir(workspace.path())
            .args(["run", "--tree-shake", "--optimize", "main.prpl"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{source} {out:?}");
        assert_eq!(out.stdout, b"7\n", "{source}");
        assert!(out.stderr.is_empty(), "{out:?}");
    });
}

#[test]
fn text_comparisons_preserve_order_and_short_circuit() {
    let workspace = TempWorkspace::new("text-comparison");
    let source = r"
fn sample(n: int): text { print(n)
    return `word` }
fn compare(enabled: bool): bool { return enabled && sample(1) == sample(2) }
print(compare(false))
print(compare(true))
";
    check_execution(&workspace, source, 0, "false\n1\n2\ntrue\n", "");
}
