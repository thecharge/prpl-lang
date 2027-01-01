//! Wave C Part 2 E2E tests (`Task 16.3`):
//! End-to-end OpenTelemetry across `@span("name")`, `--otel [off|file|stream]`,
//! `--otel-out`, `TRACEPARENT` W3C propagation, `cluster.toml`, `prpl run`,
//! `prpl run --vm`, `prpl build` (`PassTracer`), and `prpl profile` (real timings & `spans.jsonl`).

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn prpl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prpl"))
}

const TRACED_SRC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/prpl/crates/prpl-cli/wave_c_otel_traced_src.prpl"
));

#[test]
fn task_16_3_otel_native_traceparent_and_off_mode() {
    let dir = tempfile::tempdir().expect("tmp");
    let prog = dir.path().join("traced.prpl");
    fs::write(&prog, TRACED_SRC).expect("write prog");

    let trace_id = "0123456789abcdef0123456789abcdef";
    let parent_id = "fedcba9876543210";
    let traceparent = format!("00-{trace_id}-{parent_id}-01");

    // 1. Native `prpl run --otel file --otel-out` with W3C TRACEPARENT
    let native_spans = dir.path().join("native_spans.jsonl");
    let run_native = Command::new(prpl_bin())
        .args([
            "run",
            "--otel",
            "file",
            "--otel-out",
            native_spans.to_str().unwrap(),
            prog.to_str().unwrap(),
        ])
        .env(prpl_constants::env::HOST_TRACEPARENT, &traceparent)
        .env(prpl_constants::env::NODE_ID, "node-a")
        .env(prpl_constants::env::TRANSPORT, "tcp")
        .output()
        .expect("run native otel");
    assert_eq!(
        run_native.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&run_native.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run_native.stdout).trim(), "19900");

    let raw_native = fs::read_to_string(&native_spans).expect("read native spans");
    let parsed_native: Vec<serde_json::Value> = raw_native
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid otel json line"))
        .collect();
    assert!(parsed_native.len() >= 2, "{parsed_native:?}");
    let cw = parsed_native
        .iter()
        .find(|v| v["name"] == "compute_work")
        .expect("compute_work span");
    let root = parsed_native
        .iter()
        .find(|v| v["name"] == "program")
        .expect("program span");
    assert_eq!(cw["trace_id"], trace_id);
    assert_eq!(root["trace_id"], trace_id);
    assert_eq!(root["parent_span_id"], parent_id);
    assert_eq!(cw["parent_span_id"], root["span_id"]);
    assert_eq!(cw["node_id"], "node-a");
    assert_eq!(cw["transport"], "tcp");
    assert!(cw["attributes"]["rss_bytes"].as_i64().unwrap_or(0) > 0);

    // 2. Native `mode = off` produces zero spans / zero file writes
    let off_spans = dir.path().join("off_spans.jsonl");
    let run_off = Command::new(prpl_bin())
        .args([
            "run",
            "--otel",
            "off",
            "--otel-out",
            off_spans.to_str().unwrap(),
            prog.to_str().unwrap(),
        ])
        .output()
        .expect("run off");
    assert_eq!(run_off.status.code(), Some(0));
    assert!(!off_spans.exists(), "mode=off must not write spans file");
}

#[test]
fn task_16_3_otel_vm_build_passtracer_and_profile_real_spans() {
    let dir = tempfile::tempdir().expect("tmp");
    let prog = dir.path().join("traced.prpl");
    fs::write(&prog, TRACED_SRC).expect("write prog");
    let trace_id = "0123456789abcdef0123456789abcdef";
    let traceparent = format!("00-{trace_id}-fedcba9876543210-01");

    // 1. `prpl run --vm --otel stream` emits valid OTel JSONL to stderr
    let run_vm = Command::new(prpl_bin())
        .args(["run", "--vm", "--otel", "stream", prog.to_str().unwrap()])
        .env("TRACEPARENT", &traceparent)
        .output()
        .expect("run vm otel");
    assert_eq!(run_vm.status.code(), Some(0));
    let vm_err = String::from_utf8_lossy(&run_vm.stderr);
    assert!(vm_err.contains("\"name\":\"compute_work\""), "{vm_err}");
    assert!(vm_err.contains(trace_id), "{vm_err}");

    // 2. `prpl build --otel file` exports PassTracer compiler pass spans
    let build_spans = dir.path().join("build_spans.jsonl");
    let bin_out = dir.path().join("traced_bin");
    let build_res = Command::new(prpl_bin())
        .args([
            "build",
            "--otel",
            "file",
            "--otel-out",
            build_spans.to_str().unwrap(),
            prog.to_str().unwrap(),
            "-o",
            bin_out.to_str().unwrap(),
        ])
        .output()
        .expect("build otel");
    assert_eq!(build_res.status.code(), Some(0));
    let build_raw = fs::read_to_string(&build_spans).expect("read build spans");
    assert!(build_raw.contains("build.parse_check_lower"), "{build_raw}");
    assert!(build_raw.contains("build.emit_c11"), "{build_raw}");
    assert!(build_raw.contains("build.compile_native"), "{build_raw}");

    // 3. `prpl profile --otel file` writes real `spans.jsonl` and reports real timings
    let prof_spans = dir.path().join("prof_spans.jsonl");
    let prof_res = Command::new(prpl_bin())
        .args([
            "profile",
            "--otel",
            "file",
            "--otel-out",
            prof_spans.to_str().unwrap(),
            prog.to_str().unwrap(),
        ])
        .output()
        .expect("profile otel");
    assert_eq!(prof_res.status.code(), Some(0));
    let prof_stdout = String::from_utf8_lossy(&prof_res.stdout);
    assert!(prof_stdout.contains("fn work: 1 calls"), "{prof_stdout}");
    assert!(
        prof_spans.is_file(),
        "prpl profile --otel file must write spans file"
    );
    let prof_raw = fs::read_to_string(&prof_spans).expect("read prof spans");
    assert!(prof_raw.contains("\"name\":\"compute_work\""), "{prof_raw}");
}
