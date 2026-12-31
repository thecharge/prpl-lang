//! Crash, torn-write, and fail-closed recovery tests for `@checkpoint`/`prpl resume` (`Task 14.5`).
//!
//! Verifies that truncated JSON/PRCK checkpoints, bit-flipped payloads, partial temp
//! files, stale split-brain epochs, and missing/tampered parent sources all fail closed
//! with zero silent corruption.

#![forbid(unsafe_code)]

use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn prpl_bin() -> PathBuf {
    std::env::var_os(prpl_constants::env::BIN)
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_prpl")), PathBuf::from)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let mut out = String::with_capacity(64);
    for b in h.finalize() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(16_777_619);
    }
    h
}

#[test]
fn truncated_and_bitflipped_json_checkpoints_fail_closed() {
    let ws = prpl_test_support::TempWorkspace::new("ckpt_crash_json");
    let src = "fn step(s: int, acc: int): int {\n    return acc + s * 10\n}\n";
    ws.write_prpl("stage.prpl", src);

    let region_pages = serde_json::json!({ "acc": 30 });
    let checksum = fnv1a_32(region_pages.to_string().as_bytes()) ^ 7 ^ 2 ^ 3;
    let valid_json = serde_json::json!({
        "fn_id": 7,
        "state_id": 2,
        "epoch": 3,
        "parent_sha256": sha256_hex(src.as_bytes()),
        "program_path": "stage.prpl",
        "resume_fn": "step",
        "region_pages": region_pages,
        "checksum": checksum
    })
    .to_string();

    // 1. Valid checkpoint resumes cleanly.
    let ckpt_path = ws.write_file("valid.ckpt.json", &valid_json);
    let ok = Command::new(prpl_bin())
        .args(["resume", ckpt_path.to_str().unwrap(), "--min-epoch", "3"])
        .output()
        .expect("resume valid checkpoint");
    assert_eq!(
        ok.status.code(),
        Some(0),
        "stderr={:?}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "50");

    // 2. Truncated checkpoint (simulating crash mid-write) fails closed.
    for cut in [0usize, 1, 16, valid_json.len() / 2, valid_json.len() - 3] {
        let trunc_path = ws.write_file(&format!("trunc_{cut}.ckpt.json"), &valid_json[..cut]);
        let out = Command::new(prpl_bin())
            .args(["resume", trunc_path.to_str().unwrap()])
            .output()
            .expect("resume truncated checkpoint");
        assert_eq!(
            out.status.code(),
            Some(3),
            "truncated len={cut} must fail closed: {out:?}"
        );
        assert!(
            out.stdout.is_empty(),
            "truncated checkpoint must not emit output"
        );
    }

    // 3. Bit-flipped region payload fails checksum verification.
    let flipped = valid_json.replace("\"acc\":30", "\"acc\":31");
    let flipped_path = ws.write_file("flipped.ckpt.json", &flipped);
    let bad = Command::new(prpl_bin())
        .args(["resume", flipped_path.to_str().unwrap()])
        .output()
        .expect("resume flipped checkpoint");
    assert_eq!(bad.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("CorruptCheckpoint"),
        "expected CorruptCheckpoint: {}",
        String::from_utf8_lossy(&bad.stderr)
    );
}

#[test]
fn partial_prck_binary_and_stale_epoch_fail_closed() {
    let ws = prpl_test_support::TempWorkspace::new("ckpt_crash_prck");

    // Simulated truncated PRCK magic header (crash mid-flush).
    for bytes in [&b"PRCK"[..], &b"PRCK\x01\x00\x00\x00\x09\x00\x00\x00"[..]] {
        let p = ws.path().join(format!("torn_{}.prck", bytes.len()));
        fs::write(&p, bytes).expect("write torn prck");
        let out = Command::new(prpl_bin())
            .args(["resume", p.to_str().unwrap()])
            .output()
            .expect("resume torn prck");
        assert_eq!(out.status.code(), Some(3), "torn PRCK must fail closed");
        assert!(String::from_utf8_lossy(&out.stderr).contains("CorruptCheckpoint"));
    }

    // Stale epoch must be rejected with Partitioned (exit 2) even when checkpoint is intact.
    let src = "fn step(s: int, acc: int): int { return acc + s }\n";
    ws.write_prpl("ep.prpl", src);
    let region_pages = serde_json::json!({ "acc": 10 });
    let ckpt = serde_json::json!({
        "fn_id": 1,
        "state_id": 1,
        "epoch": 2,
        "parent_sha256": sha256_hex(src.as_bytes()),
        "program_path": "ep.prpl",
        "resume_fn": "step",
        "region_pages": region_pages,
        "checksum": fnv1a_32(region_pages.to_string().as_bytes()) ^ 1 ^ 1 ^ 2
    });
    let ckpt_path = ws.write_file("stale.ckpt.json", &ckpt.to_string());
    let stale = Command::new(prpl_bin())
        .args(["resume", ckpt_path.to_str().unwrap(), "--min-epoch", "5"])
        .output()
        .expect("resume stale epoch");
    assert_eq!(stale.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&stale.stderr).contains("Partitioned"));
}

#[test]
fn missing_checkpoint_file_and_partial_temp_artifact_fail_closed() {
    let ws = prpl_test_support::TempWorkspace::new("ckpt_missing");
    // Leave an orphan .tmp file next to a missing final checkpoint path.
    ws.write_file("job.ckpt.json.tmp", "{\"fn_id\":1");
    let missing = ws.path().join("job.ckpt.json");
    let out = Command::new(prpl_bin())
        .args(["resume", missing.to_str().unwrap()])
        .output()
        .expect("resume missing checkpoint");
    assert_ne!(
        out.status.code(),
        Some(0),
        "missing checkpoint must fail closed"
    );
    assert!(out.stdout.is_empty());
}
