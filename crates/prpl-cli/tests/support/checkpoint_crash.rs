//! Interrupt the real writer at each persistence barrier and replay with the candidate CLI.
use super::{prpl_bin, sha256_hex};
use prpl_constants::env::{CHECKPOINT_OUT, CHECKPOINT_PROGRAM, CHECKPOINT_SHA256, STAGE_TOKEN};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

const STEP: &str = "@checkpoint\nfn step(x: int): int { return x + 10 }\n";
const CANARY: &str = "private-checkpoint-test-value";

fn build(dir: &Path, name: &str, source: &str) {
    let path = dir.join(format!("{name}.prpl"));
    fs::write(&path, source).unwrap();
    let result = Command::new(prpl_bin())
        .args(["build", "--level", "3"])
        .arg(path)
        .arg("-o")
        .arg(dir.join(name))
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

fn write(dir: &Path, name: &str, inject: Option<&str>) -> std::process::Output {
    let binary = dir.join(name);
    let mut cmd = if let Some(spec) = inject {
        let mut trace = Command::new("strace");
        trace
            .args(["-qq", "-e", "trace=write,writev,fsync,rename", "-e", spec])
            .arg(binary);
        trace
    } else {
        Command::new(binary)
    };
    let out = cmd
        .current_dir(dir)
        .env(CHECKPOINT_OUT, "state.json")
        .env(CHECKPOINT_PROGRAM, "step.prpl")
        .env(CHECKPOINT_SHA256, sha256_hex(STEP.as_bytes()))
        .env(STAGE_TOKEN, CANARY)
        .output()
        .unwrap();
    for stream in [&out.stdout, &out.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains(CANARY));
    }
    out
}

fn recover(dir: &Path, expected: &str) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("state.json")
        {
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
            let bytes = fs::read_to_string(path).unwrap();
            assert!(!bytes.contains(CANARY));
            serde_json::from_str::<serde_json::Value>(&bytes).unwrap();
        }
    }
    let out = Command::new(prpl_bin())
        .arg("resume")
        .arg(dir.join("state.json"))
        .arg("--expect-sha256")
        .arg(sha256_hex(STEP.as_bytes()))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), expected);
}

#[test]
fn sigkill_and_io_faults_preserve_committed_state() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("step.prpl"), STEP).unwrap();
    build(dir, "first", &format!("{STEP}print(step(1))"));
    build(dir, "next", &format!("{STEP}print(step(2))"));
    for (spec, expected) in [
        ("inject=write,writev:signal=SIGKILL:when=1", "21"),
        ("inject=fsync:signal=SIGKILL:when=1", "21"),
        ("inject=fsync:signal=SIGKILL:when=2", "21"),
        ("inject=fsync:signal=SIGKILL:when=3", "22"),
        ("inject=fsync:error=EIO:when=1", "21"),
        ("inject=fsync:error=EIO:when=2", "21"),
        ("inject=rename:error=EIO:when=1", "21"),
        ("inject=fsync:error=EIO:when=3", "22"),
    ] {
        assert!(write(dir, "first", None).status.success());
        let out = write(dir, "next", Some(spec));
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        if spec.contains("SIGKILL") {
            assert!(err.contains("killed by SIGKILL"), "{err}");
        } else {
            assert!(
                err.contains("Cannot persist checkpoint atomically"),
                "{err}"
            );
        }
        recover(dir, expected);
        println!("{spec} recovered {expected}");
    }
    assert!(write(dir, "next", None).status.success());
    recover(dir, "22");
    println!("4 SIGKILL recoveries, 4 I/O fault recoveries, 0 corrupt files, 0 canary disclosures");
}

#[test]
fn credential_fields_are_rejected_before_opening_a_checkpoint() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    build(
        dir,
        "secret",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-cli/checkpoint_crash_credential_fields_are_rejected_before_opening_a_.prpl"
        )),
    );
    let out = write(dir, "secret", None);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("Checkpoint state contains sensitive fields")
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("sentinel"));
    assert!(out.stdout.is_empty());
    assert!(!fs::read_dir(dir).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("state.json")
    }));
}
