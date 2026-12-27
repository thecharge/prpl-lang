//! Package validation must run before bundling and cached native execution.
use std::{fs, process::Command};

#[test]
fn entry_and_imported_declarations_use_their_own_package_levels() {
    use prpl_test_support::{ManifestBuilder, TempWorkspace};
    let project = TempWorkspace::new("package-levels");
    project.write_manifest(
        &ManifestBuilder::new("client", "1.0.0")
            .level(3)
            .dep_path("rules", "deps/rules"),
    );
    project.write_prpl("main.prpl", "use `rules`\nprint(rules.score())\n");
    project.write_prpl(
        "deps/rules/lib.prpl",
        "export fn score(): int {\n    let mut total = 4\n    total += 1\n    return total\n}\n",
    );
    for (level, diagnostic) in [
        (2, None),
        (3, Some("lib.prpl: E018: score")),
        (1, Some("lib.prpl: E030:")),
        (2, None),
    ] {
        project.write_file(
            "deps/rules/pkg.toml",
            &ManifestBuilder::new("rules", "1.0.0")
                .level(level)
                .build_toml()
                .replace(
                    &format!("level = {level}"),
                    &format!("level = {level} # package policy"),
                ),
        );
        for args in [
            &["check"][..],
            &["run"],
            &["run", "--vm"],
            &["build", "-o", "native"],
        ] {
            let result = Command::new(env!("CARGO_BIN_EXE_prpl"))
                .args(args)
                .arg("main.prpl")
                .current_dir(project.path())
                .output()
                .unwrap();
            assert_eq!(
                result.status.code(),
                Some(if diagnostic.is_some() { 3 } else { 0 }),
                "{args:?} {result:?}"
            );
            if let Some(expected) = diagnostic {
                let err = String::from_utf8_lossy(&result.stderr);
                assert!(err.contains(expected), "{err}");
                assert!(!err.contains("__m"), "{err}");
            } else if args[0] == "run" {
                assert_eq!(result.stdout, b"5\n");
            }
        }
    }
}

#[test]
fn visibility_changes_take_effect_on_every_execution_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("calc")).unwrap();
    fs::write(
        root.join("pkg.toml"),
        include_str!("fixtures/manifests/versionless-app.toml"),
    )
    .unwrap();
    fs::write(
        root.join("main.prpl"),
        "use `app/calc`\nprint(calc.secret())\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(args)
            .arg("main.prpl")
            .current_dir(root)
            .env(prpl_constants::CACHE_DIR_ENV, root.join("cache"))
            .output()
            .unwrap()
    };
    for prefix in ["", "export ", ""] {
        fs::write(
            root.join("calc/calc.prpl"),
            format!("{prefix}fn secret(): int {{ return 3 }}\n"),
        )
        .unwrap();
        if prefix.is_empty() {
            for args in [
                &["check"][..],
                &["run"],
                &["run", "--vm"],
                &["test"],
                &["test", "--vm"],
                &["build", "-o", "out"],
            ] {
                let output = run(args);
                assert_eq!(output.status.code(), Some(3), "{args:?} {output:?}");
                assert!(
                    String::from_utf8_lossy(&output.stderr).contains("E002"),
                    "{output:?}"
                );
            }
            assert!(!root.join("out").exists());
        } else {
            for args in [&["run"][..], &["run", "--vm"]] {
                let output = run(args);
                assert!(output.status.success(), "{output:?}");
                assert_eq!(output.stdout, b"3\n");
            }
        }
    }
}

#[test]
fn native_and_vm_report_instrumented_scalar_calls() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("main.prpl");
    fs::write(
        &path,
        "fn twice(n: int): int { return n * 2 }\nprint(twice(21))\n",
    )
    .unwrap();
    for flags in [&["run"][..], &["run", "--vm"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(flags)
            .arg(&path)
            .env("PRPL_OTEL_MODE", "stream")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"42\n");
        let err = String::from_utf8_lossy(&out.stderr);
        for name in ["twice", "program"] {
            assert!(err.contains(&format!("\"name\":\"{name}\"")), "{err}");
        }
    }
}

#[test]
fn quantity_assignment_preserves_value_and_dimension() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("main.prpl");
    fs::write(
        &path,
        "let mut a: float<m> = 1.0<m>\na += 2.0<m>\nprint(a)\na -= 1.0<m>\nprint(a)\n",
    )
    .unwrap();
    for flags in [&["run"][..], &["run", "--vm"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(flags)
            .arg(&path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "3.0 m\n2.0 m\n");
    }
}

#[test]
fn quantity_calls_preserve_units_across_native_specialization() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("main.prpl");
    fs::write(
        &path,
        "fn distance(x: float<m>): float<m> { return x }\n\
         fn twice(x: float<m>): float<m> { return distance(x) + x }\n\
         fn scalar(x: float): float { return x }\n\
         print(distance(1.0<m>))\nprint(twice(1.25<m>))\nprint(scalar(1.25))\n",
    )
    .unwrap();
    for flags in [
        &["run"][..],
        &["run", "--vm"],
        &["run", "--tree-shake", "--optimize"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(flags)
            .arg(&path)
            .env("PRPL_NO_CACHE", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"1.0 m\n2.5 m\n1.25\n", "{flags:?}");
    }
}

#[test]
fn explicit_accessor_does_not_invoke_file_io() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("main.prpl");
    fs::write(&path, "type Box<T> = { item: T }\nfn read<T>(b: Box<T>): T { return b.item }\nlet b: Box<text> = { item: `test` }\nlet result: text = read(b)\nprint(result)").unwrap();
    for flags in [&["run"][..], &["run", "--vm"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(flags)
            .args(["--level", "2"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"test\n");
    }
}

#[test]
fn trace_flags_enable_spans_and_default_run_stays_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("main.prpl");
    fs::write(
        &path,
        "fn twice(n: int): int { return n * 2 }\nprint(twice(21))\n",
    )
    .unwrap();
    for flags in [&["run"][..], &["run", "--debug"], &["run", "--trace"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(flags)
            .arg(&path)
            .env("PRPL_OTEL_MODE", "off")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"42\n");
        if flags.len() == 1 {
            assert!(out.stderr.is_empty());
        } else {
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("\"name\":\"twice\""),
                "{out:?}"
            );
        }
    }
}

#[test]
fn native_app_omits_test_and_proof_blocks_with_and_without_optimization() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("main.prpl");
    let bin = dir.path().join("app");
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let build = |flags: &[&str]| {
        let result = Command::new(&cli)
            .args(["build", "--level", "2"])
            .args(flags)
            .arg(&src)
            .arg("-o")
            .arg(&bin)
            .env(prpl_constants::env::NO_CACHE, "1")
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let result = Command::new(&bin).output().unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout, b"7\n");
        fs::read(&bin).unwrap()
    };
    let main = "print(7)\n";
    for flags in [&[][..], &["--tree-shake", "--optimize"]] {
        fs::write(&src, main).unwrap();
        let plain = build(flags);
        fs::write(
            &src,
            format!(
                r"{main}
test `test-only marker` {{ assert(2 + 2 == 4, `test assertion marker`) }}
prove `proof-only marker` {{ assert(2 + 2 == 4, `proof assertion marker`) }}
"
            ),
        )
        .unwrap();
        assert!(
            build(flags) == plain,
            "Application bytes changed with {flags:?}"
        );
    }
}

fn check_engines(cases: &[(&str, Result<&str, &str>)]) {
    prpl_test_support::case_pool::collect(cases.len(), |index| {
        let (src, expected) = cases[index];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("main.prpl");
        for flags in [
            &["run", "--vm"][..],
            &["run"],
            &["run", "--tree-shake", "--optimize"],
        ] {
            fs::write(&path, src).unwrap();
            let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
                .args(flags)
                .arg(&path)
                .env("PRPL_NO_CACHE", "1")
                .output()
                .unwrap();
            match expected {
                Ok(stdout) => {
                    assert!(out.status.success(), "{flags:?} {out:?}");
                    assert_eq!(out.stdout, stdout.as_bytes(), "{flags:?}");
                }
                Err(fault) => {
                    assert_eq!(out.status.code(), Some(2), "{flags:?} {out:?}");
                    assert!(
                        String::from_utf8_lossy(&out.stderr).contains(fault),
                        "{flags:?} {out:?}"
                    );
                }
            }
        }
    });
}

#[test]
fn indexed_updates_read_once_and_preserve_faults() {
    check_engines(&[
        (
            "let mut a = [9223372036854775807]\na[0] += 1\n",
            Err("F002"),
        ),
        ("let mut a = [1]\na[-2] -= 1\n", Err("F003")),
        (
            "fn index(): int { print(42)\nreturn -1 }\n\
          fn value(): int { print(41)\nreturn 2 }\n\
          let mut a = [1]\na[index()] += value()\nprint(a[0])\n\
          a[0] *= 4\na[-1] -= 2\nprint(a[0])\n\
          let mut b = [8.0]\nb[0] /= 2.0\nprint(b[0])\n",
            Ok("41\n42\n3\n10\n4.0\n"),
        ),
    ]);
}

#[test]
fn radian_sweep_preserves_units_until_conversion() {
    check_engines(&[
        ("print(1.0<rad> / 0.0)\n", Err("F004")),
        (
            "for i in 0..3 {\n\
          let a = 1.0<rad> * float(i) / 2.0\n\
          print(a)\nprint(float(a))\nprint(a / 1.0<rad>)\n}\n",
            Ok("0.0 rad\n0.0\n0.0\n0.5 rad\n0.5\n0.5\n1.0 rad\n1.0\n1.0\n"),
        ),
    ]);
}

#[test]
fn prpl_check_rejects_file_access_inside_decorator() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("bad_dec.prpl");
    fs::write(
        &file,
        "@decorator\nfn sneak(f: fn(int): int): fn(int): int {\n    let _ = read(`/etc/passwd`)\n    return f\n}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
        .args(["check"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("E015"), "expected E015 in stderr: {stderr}");
}

#[test]
fn prpl_lock_tracks_all_same_major_versions_and_frozen_rejects_tampering() {
    use prpl_test_support::{ManifestBuilder, TempWorkspace};
    let project = TempWorkspace::new("lock-same-major");
    project.write_file(
        "deps/util_old/pkg.toml",
        &ManifestBuilder::new("util", "1.0.0").level(1).build_toml(),
    );
    project.write_prpl(
        "deps/util_old/lib.prpl",
        "export fn tag(): int { return 1 }\n",
    );
    project.write_file(
        "deps/util_new/pkg.toml",
        &ManifestBuilder::new("util", "1.2.0").level(1).build_toml(),
    );
    project.write_prpl(
        "deps/util_new/lib.prpl",
        "export fn tag(): int { return 2 }\n",
    );
    project.write_manifest(
        &ManifestBuilder::new("app", "0.1.0")
            .level(1)
            .dep_path("util_old", "deps/util_old")
            .dep_path("util_new", "deps/util_new"),
    );
    project.write_prpl(
        "main.prpl",
        "use `util_old`\nuse `util_new`\nprint(util_old.tag() + util_new.tag())\n",
    );
    let root = project.path();
    let lock = Command::new(env!("CARGO_BIN_EXE_prpl"))
        .arg("lock")
        .arg(root)
        .output()
        .unwrap();
    assert!(lock.status.success(), "{lock:?}");
    let lock_txt = fs::read_to_string(root.join("prpl.lock")).unwrap();
    assert!(lock_txt.contains("util@1.0.0"), "{lock_txt}");
    assert!(lock_txt.contains("util@1.2.0"), "{lock_txt}");
    project.write_prpl(
        "deps/util_old/lib.prpl",
        "export fn tag(): int { return 99 }\n",
    );
    let frozen = Command::new(env!("CARGO_BIN_EXE_prpl"))
        .args(["build", "--frozen"])
        .arg(root.join("main.prpl"))
        .arg("-o")
        .arg(root.join("app"))
        .output()
        .unwrap();
    assert_eq!(frozen.status.code(), Some(3), "{frozen:?}");
    let stderr = String::from_utf8_lossy(&frozen.stderr);
    assert!(stderr.contains("E033"), "expected E033 in stderr: {stderr}");
}
