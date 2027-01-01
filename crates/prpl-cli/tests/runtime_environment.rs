//! Exercise startup settings with independent child environments.
use prpl_test_support::TempWorkspace;
use serde_json::Value;
use std::process::Command;

const SOURCE: &str = r"use `std/log`
let line = log.info(`visible`, { user: `ada` })
print(line)
";
const HEADER: &str = "00-0123456789abcdef0123456789abcdef-fedcba9876543210-01";

fn observe(engine: &[&str], level: &str, header: &str, fallback: &str) -> (bool, Value) {
    let dir = TempWorkspace::new("runtime-settings");
    let file = dir.write_prpl("main.prpl", SOURCE);
    let spans = dir.path().join("trace.jsonl");
    let cli = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let run = Command::new(cli)
        .arg("run")
        .args(engine)
        .args(["--otel", "file", "--otel-out"])
        .arg(&spans)
        .arg(file)
        .env(prpl_constants::env::NO_CACHE, "1")
        .env(prpl_constants::env::LOG_LEVEL, level)
        .env(prpl_constants::env::HOST_TRACEPARENT, header)
        .env(prpl_constants::env::TRACEPARENT, fallback)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let raw = std::fs::read_to_string(spans).unwrap();
    let root = raw
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|span| span["name"] == "program")
        .unwrap();
    (
        String::from_utf8(run.stdout).unwrap().contains("visible"),
        root,
    )
}

#[test]
fn runtime_log_level_is_read_at_startup() {
    for engine in [&["--vm"][..], &[]] {
        assert!(!observe(engine, "silent", "", "").0);
        assert!(!observe(engine, " WaRnInG ", "", "").0);
        assert!(observe(engine, "warning invalid", "", "").0);
        assert!(observe(engine, "info", "", "").0);
    }
}

#[test]
fn sandbox_ignores_ambient_settings() {
    let (visible, root) = observe(&["--vm", "--sandbox"], "silent", HEADER, HEADER);
    assert!(visible);
    assert_ne!(root["trace_id"], "0123456789abcdef0123456789abcdef");
    assert_eq!(root["parent_span_id"], "0000000000000000");
}

#[test]
fn trace_context_is_validated_and_recovers() {
    for engine in [&["--vm"][..], &[]] {
        for invalid in [
            "00-0123456789abcdef0123456789abcdef-0000000000000000-01",
            "00-00000000000000000000000000000000-fedcba9876543210-01",
            "00-0123456789abcdef0123456789abcdef-fedcba9876543210-0z",
            "01-0123456789abcdef0123456789abcdef-fedcba9876543210-01",
        ] {
            let (_, root) = observe(engine, "info", invalid, HEADER);
            assert_eq!(root["parent_span_id"], "0000000000000000");
            assert_ne!(root["trace_id"], &invalid[3..35]);
        }
        for (primary, fallback) in [("", HEADER), (HEADER, "invalid")] {
            let (_, root) = observe(engine, "info", primary, fallback);
            assert_eq!(root["trace_id"], "0123456789abcdef0123456789abcdef");
            assert_eq!(root["parent_span_id"], "fedcba9876543210");
        }
    }
}

#[test]
#[cfg(target_os = "linux")]
fn native_builds_include_package_policy_and_recover_with_unchanged_source() {
    let dir = TempWorkspace::new("native-package-policy");
    let file = dir.write_prpl("main.prpl", "print(42)\n");
    let binary = dir.path().join("program");
    for backend in ["c11", "llvm"] {
        let build = || {
            let out = Command::new(env!("CARGO_BIN_EXE_prpl"))
                .env(prpl_constants::CACHE_DIR_ENV, dir.path().join("cache"))
                .args(["build", "--backend", backend])
                .arg(&file)
                .arg("-o")
                .arg(&binary)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let run = Command::new(&binary).output().unwrap();
            assert!(
                run.status.success(),
                "{}",
                String::from_utf8_lossy(&run.stderr)
            );
            assert_eq!(run.stdout, b"42\n");
            std::fs::read(&binary).unwrap()
        };
        let plain = build();
        let marker = b"F011: sandbox failed to set NO_NEW_PRIVS";
        assert!(!plain.windows(marker.len()).any(|w| w == marker));
        let manifest =
            dir.write_manifest(&prpl_test_support::ManifestBuilder::new("demo", "0.1.0"));
        let packaged = build();
        assert!(
            packaged.windows(marker.len()).any(|w| w == marker),
            "{backend}"
        );
        std::fs::remove_file(&manifest).unwrap();
        assert_eq!(build(), plain);
    }
}
