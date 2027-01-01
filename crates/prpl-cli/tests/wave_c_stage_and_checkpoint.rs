//! Wave C Part 3 E2E tests (`Task 16.4` & `Task 16.5`):
//! - Real streaming TCP `@stage("scan")` RPC between a compiled PRPL coordinator binary
//!   and a compiled PRPL worker binary (`--serve-stage scan --listen ...`), carrying W3C
//!   trace context (asserting unified 128-bit `trace_id` and `worker.parent_span_id == coord.span_id`)
//!   plus shared-secret `PRPL_STAGE_TOKEN` authentication
//! - Real `@checkpoint` state serialization (`state_json`) and verified `prpl resume` + tamper rejection.

use prpl_test_support::ChildGuard;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

fn prpl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prpl"))
}

fn free_local_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    l.local_addr().expect("addr").port()
}

fn build_dist_scan_fixture(dir: &Path) -> PathBuf {
    let data = dir.join("logs.ndjson");
    let mut lines = String::new();
    for i in 0..40 {
        let lvl = if i % 4 == 0 { "error" } else { "info" };
        let lat = 100 + i * 10;
        let _ = writeln!(
            lines,
            "{{\"service\":\"checkout\",\"level\":\"{lvl}\",\"latency_ms\":{lat}}}"
        );
    }
    fs::write(&data, &lines).expect("write logs");

    let src = format!(
        r"
type LogEvent = {{
    service: text,
    level: text,
    latency_ms: int
}}

@stage(`scan`)
@allow_mutation(`counts matching log events in chunk`)
fn scan_chunk(chunk: text): int {{
    let mut m = 0
    for line in chunk.split(`\n`) {{
        let ev = line as LogEvent or skip
        if ev.level == `error` && ev.latency_ms >= 200 {{
            m += 1
        }}
    }}
    return m
}}

@allow_mutation(`accumulates chunk matches`)
let mut total = 0
for chunk in read_chunks(`{path}`, 1024) {{
    let got = scan_chunk(chunk) or -999
    total += got
}}
print(total)
",
        path = data.display()
    );
    let prog = dir.join("dist_scan.prpl");
    let bin = dir.join("dist_scan");
    fs::write(&prog, &src).expect("write prog");
    let build = Command::new(prpl_bin())
        .args([
            "build",
            "--level",
            "3",
            prog.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("build dist_scan");
    assert_eq!(
        build.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&build.stderr)
    );
    bin
}

#[test]
fn task_16_4_streaming_tcp_stage_rpc_with_unified_otel_trace_and_auth() {
    let dir = tempfile::tempdir().expect("tmp");
    let bin = build_dist_scan_fixture(dir.path());

    let local = Command::new(&bin).output().expect("run local");
    assert!(local.status.success());
    let local_out = String::from_utf8_lossy(&local.stdout).trim().to_owned();
    assert_eq!(local_out, "7", "expected 7 matching error lines");

    let port = free_local_port();
    let addr = format!("127.0.0.1:{port}");
    let worker_spans = dir.path().join("worker_spans.jsonl");
    let coord_spans = dir.path().join("coord_spans.jsonl");

    let mut worker_cmd = Command::new(&bin);
    worker_cmd
        .args(["--serve-stage", "scan", "--listen", &addr])
        .env(prpl_constants::env::STAGE_ONCE, "1")
        .env(prpl_constants::env::STAGE_TOKEN, "wavec-secret")
        .env(prpl_constants::env::OTEL_MODE, "file")
        .env(prpl_constants::env::OTEL_OUT, &worker_spans)
        .env(prpl_constants::env::NODE_ID, "worker-2")
        .env(prpl_constants::env::TRANSPORT, "tcp");
    let worker = ChildGuard::spawn_piped(&mut worker_cmd).expect("spawn worker");

    thread::sleep(Duration::from_millis(120));

    let coord = Command::new(&bin)
        .env(prpl_constants::env::STAGE_SCAN_ADDR, &addr)
        .env(prpl_constants::env::STAGE_TOKEN, "wavec-secret")
        .env(prpl_constants::env::OTEL_MODE, "file")
        .env(prpl_constants::env::OTEL_OUT, &coord_spans)
        .env(prpl_constants::env::NODE_ID, "coord-1")
        .env(prpl_constants::env::TRANSPORT, "tcp")
        .output()
        .expect("run coord");
    let worker_out = worker.wait_with_output().expect("wait worker");
    assert!(
        coord.status.success(),
        "coord stderr={}",
        String::from_utf8_lossy(&coord.stderr)
    );
    assert!(
        worker_out.status.success(),
        "worker stderr={}",
        String::from_utf8_lossy(&worker_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&coord.stdout).trim(),
        local_out,
        "2-process TCP @stage output must match local execution bit-for-bit"
    );

    verify_unified_stage_spans(&coord_spans, &worker_spans);
}

fn verify_unified_stage_spans(coord_spans: &Path, worker_spans: &Path) {
    let c_spans: Vec<serde_json::Value> = fs::read_to_string(coord_spans)
        .expect("coord spans")
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect();
    let w_spans: Vec<serde_json::Value> = fs::read_to_string(worker_spans)
        .expect("worker spans")
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect();
    let rpc_span = c_spans
        .iter()
        .find(|s| s["name"] == "stage.scan.rpc")
        .expect("coord rpc span");
    let exec_span = w_spans
        .iter()
        .find(|s| s["name"] == "stage.scan.exec")
        .expect("worker exec span");
    assert_eq!(rpc_span["trace_id"], exec_span["trace_id"]);
    assert_eq!(exec_span["parent_span_id"], rpc_span["span_id"]);
    assert_eq!(rpc_span["node_id"], "coord-1");
    assert_eq!(exec_span["node_id"], "worker-2");
}

#[test]
fn task_16_5_checkpoint_state_serialization_and_verified_resume() {
    let dir = tempfile::tempdir().expect("tmp");
    let prog = dir.path().join("ckpt_prog.prpl");
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-cli/wave_c_stage_and_checkpoint_task_16_5_checkpoint_state_serialization_and_ver.prpl"
    ));
    fs::write(&prog, src).expect("write ckpt_prog");
    let mut hasher = Sha256::new();
    hasher.update(src.as_bytes());
    let mut sha = String::with_capacity(64);
    for b in hasher.finalize() {
        let _ = write!(sha, "{b:02x}");
    }

    let driver = dir.path().join("run_ckpt.prpl");
    fs::write(&driver, format!("{src}\nprint(step(32))\n")).expect("write driver");
    let bin = dir.path().join("run_ckpt");
    let build = Command::new(prpl_bin())
        .args([
            "build",
            "--level",
            "3",
            driver.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ])
        .output()
        .expect("build ckpt");
    assert_eq!(
        build.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&build.stderr)
    );

    let ckpt_file = dir.path().join("step.ckpt.json");
    let run = Command::new(&bin)
        .env(prpl_constants::env::CHECKPOINT_OUT, &ckpt_file)
        .env(prpl_constants::env::CHECKPOINT_PROGRAM, "ckpt_prog.prpl")
        .env(prpl_constants::env::CHECKPOINT_SHA256, &sha)
        .output()
        .expect("run ckpt");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "42");
    assert!(ckpt_file.is_file());

    let resume = Command::new(prpl_bin())
        .args([
            "resume",
            ckpt_file.to_str().unwrap(),
            "--expect-sha256",
            &sha,
        ])
        .output()
        .expect("prpl resume");
    assert_eq!(
        resume.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&resume.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&resume.stdout).trim(), "52");

    let tampered = fs::read_to_string(&ckpt_file)
        .unwrap()
        .replace("\"state_json\":42", "\"state_json\":999")
        .replace("\"region_pages\":42", "\"region_pages\":999");
    let bad_file = dir.path().join("bad.ckpt.json");
    fs::write(&bad_file, tampered).unwrap();
    let bad = Command::new(prpl_bin())
        .args(["resume", bad_file.to_str().unwrap()])
        .output()
        .expect("bad resume");
    assert_eq!(bad.status.code(), Some(3));
}
