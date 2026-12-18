//! Run the generated freestanding code through the public embedded ABI.
use super::{CASES, inventory};
use prpl_stdlib::BUILTINS;
use prpl_test_support::{TempWorkspace, conformance::header};
use std::process::Command;

#[test]
fn embedded_catalog_matches_the_registered_profile() {
    let compiler = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let mut failures = Vec::new();
    for ((file, source), builtin) in inventory(CASES.as_ref()).into_iter().zip(BUILTINS) {
        let work = TempWorkspace::new("freestanding");
        work.write_prpl(&file, &source);
        let build = Command::new(&compiler)
            .current_dir(work.path())
            .env(prpl_constants::env::NO_CACHE, "1")
            .args([
                "build",
                "--level",
                "3",
                "--profile",
                "embedded",
                "--emit-c",
                &file,
            ])
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&build.stderr);
        if !builtin.targets.embedded {
            if build.status.success()
                || !err.contains(&format!("forbids OS builtin '{}'", builtin.name))
            {
                failures.push(format!("{file}: expected rejection, got {err}"));
            }
            continue;
        }
        if !build.status.success() {
            failures.push(format!("{file}: {err}"));
            continue;
        }
        let expected = if header(&source, "command").is_some() {
            String::new()
        } else {
            source
                .lines()
                .filter_map(|s| s.strip_prefix("// expect: "))
                .fold(String::new(), |mut output, line| {
                    output.push_str(line);
                    output.push('\n');
                    output
                })
        };
        if let Err(message) = execute(&work, &build.stdout, &expected) {
            failures.push(format!("{file}: {message}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn execute(work: &TempWorkspace, source: &[u8], expected: &str) -> Result<(), String> {
    work.write_file("program.c", std::str::from_utf8(source).unwrap());
    work.write_file("embedded.h", prpl_backend_c11::EMBEDDED_C_HEADER);
    work.write_file("main.c", include_str!("embedded_builtin.c"));
    let cc = Command::new("gcc")
        .current_dir(work.path())
        .args([
            "-std=c11",
            "-ffreestanding",
            "-fno-builtin",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wno-unused-function",
            "program.c",
            "main.c",
            "-lm",
            "-o",
            "run",
        ])
        .output()
        .unwrap();
    if !cc.status.success() {
        return Err(String::from_utf8_lossy(&cc.stderr)
            .chars()
            .take(240)
            .collect());
    }
    let run = Command::new("timeout")
        .current_dir(work.path())
        .args(["5s", "./run"])
        .output()
        .unwrap();
    if !run.status.success() || !run.stderr.is_empty() || run.stdout != expected.as_bytes() {
        return Err(format!("{run:?}, expected {expected:?}"));
    }
    Ok(())
}

#[test]
fn package_permissions_are_checked_before_execution() {
    let compiler = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    for ((file, source), builtin) in inventory(CASES.as_ref()).into_iter().zip(BUILTINS) {
        let Some(cap) = builtin.capability else {
            continue;
        };
        let work = TempWorkspace::new("capability");
        work.write_prpl(&file, &source);
        let manifest = prpl_test_support::ManifestBuilder::new("scope", "0.1.0")
            .level(3)
            .build_toml();
        let granted = match cap {
            "fs:read" => "fs = \"read\"",
            "fs:write" => "fs = \"write\"",
            "env" => "env = true",
            _ => panic!("missing grant for {cap}"),
        };
        let denied = if cap == "fs:write" {
            "fs = \"read\""
        } else {
            "fs = \"none\""
        };
        work.write_file(
            "pkg.toml",
            &format!("{manifest}\n[capabilities]\n{denied}\n"),
        );
        let invoke = |args: &[&str]| {
            Command::new(&compiler)
                .current_dir(work.path())
                .env(prpl_constants::env::NO_CACHE, "1")
                .args(args)
                .arg(&file)
                .output()
                .unwrap()
        };
        for args in [
            &["check"][..],
            &["run", "--vm"],
            &["run"],
            &["run", "--optimize", "--tree-shake"],
        ] {
            let out = invoke(args);
            let error = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(3), "{file} {out:?}");
            assert!(
                error.contains("E015") && error.contains(cap),
                "{file} {error}"
            );
            if let Some(output) = header(&source, "output-file") {
                assert!(!work.path().join(output).exists());
            }
        }
        work.write_file(
            "pkg.toml",
            &format!("{manifest}\n[capabilities]\n{granted}\n"),
        );
        let out = invoke(&["check"]);
        assert!(out.status.success(), "{file} {out:?}");
    }
}
