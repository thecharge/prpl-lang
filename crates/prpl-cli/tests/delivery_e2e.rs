//! Package validation must run before bundling and cached native execution.
use std::{fs, process::Command};

#[test]
fn visibility_changes_take_effect_on_every_execution_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("calc")).unwrap();
    fs::write(
        root.join("pkg.toml"),
        "[package]\nname = \"app\"\nlevel = 2\nentry = \"main.prpl\"\n",
    )
    .unwrap();
    fs::write(
        root.join("main.prpl"),
        "use \"app/calc\"\nprint(calc.secret())\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_prpl"))
            .args(args)
            .arg("main.prpl")
            .current_dir(root)
            .env("PRPL_CACHE_DIR", root.join("cache"))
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
fn explicit_accessor_does_not_invoke_file_io() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("main.prpl");
    fs::write(&path, "type Box<T> = { item: T }\nfn read<T>(b: Box<T>): T { return b.item }\nlet b: Box<text> = { item: \"test\" }\nlet result: text = read(b)\nprint(result)").unwrap();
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
