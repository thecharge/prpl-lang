//! Pause-migrate-resume parity and C11 binary `PRCK` checkpoint verification tests (`Task 12.3`).

use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tempfile::tempdir;

fn prpl_bin() -> PathBuf {
    std::env::var_os(prpl_constants::env::BIN)
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_prpl")), PathBuf::from)
}

#[test]
fn resume_requires_both_parent_digest_length_and_hex_digits() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("checkpoint.json");
    for (digest, status) in [
        ("0".repeat(63), 3),
        ("0".repeat(65), 3),
        ("g".repeat(64), 3),
        ("aB09".repeat(16), 0),
    ] {
        let checkpoint = serde_json::json!({"parent_sha256": digest});
        fs::write(&path, checkpoint.to_string()).unwrap();
        let output = Command::new(prpl_bin())
            .arg("resume")
            .arg(&path)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status), "{digest}: {output:?}");
        if status != 0 {
            assert!(String::from_utf8_lossy(&output.stderr).contains("CorruptCheckpoint"));
        }
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex_encode(&h.finalize())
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
fn task_12_3_pause_migrate_resume_matches_uninterrupted_execution_bit_for_bit() {
    let node_a = tempdir().unwrap();
    let node_b = tempdir().unwrap();

    // Shared PRPL `@checkpoint` pipeline program
    let pipeline_src = "fn resume_stage(start_step: int, acc_in: int): int {\n    let mut acc = acc_in\n    for step in start_step..6 {\n        acc += (step + 1) * 10\n    }\n    return acc\n}\n";
    // 1. Uninterrupted run on Node A (steps 0..6 -> 10+20+30+40+50+60 = 210)
    let full_prog = node_a.path().join("full.prpl");
    fs::write(
        &full_prog,
        format!("{pipeline_src}\nprint(resume_stage(0, 0))\n"),
    )
    .unwrap();
    let baseline = Command::new(prpl_bin())
        .args(["run", "--vm", full_prog.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(baseline.status.code(), Some(0));
    let expected_stdout = String::from_utf8_lossy(&baseline.stdout).to_string();
    assert_eq!(expected_stdout, "210\n");

    // 2. Simulate pause after step 3 (acc = 10+20+30 = 60), serialize checkpoint with frozen parent SHA-256,
    //    and migrate both frozen source and checkpoint onto Node B.
    let node_b_prog = node_b.path().join("stage.prpl");
    fs::write(&node_b_prog, pipeline_src).unwrap();
    let parent_sha = sha256_hex(pipeline_src.as_bytes());
    let region_pages = serde_json::json!({ "acc": 60 });
    let fn_id = 7u32;
    let state_id = 3u32;
    let epoch = 2u32;
    let checksum = fnv1a_32(region_pages.to_string().as_bytes()) ^ fn_id ^ state_id ^ epoch;

    let ckpt = serde_json::json!({
        "fn_id": fn_id,
        "state_id": state_id,
        "epoch": epoch,
        "parent_sha256": parent_sha,
        "program_path": "stage.prpl",
        "resume_fn": "resume_stage",
        "region_pages": region_pages,
        "checksum": checksum
    });
    let ckpt_path = node_b.path().join("task.ckpt.json");
    fs::write(&ckpt_path, serde_json::to_string_pretty(&ckpt).unwrap()).unwrap();

    // 3. Resume on Node B -> must produce exact bit-identical output `210\n`
    let resumed = Command::new(prpl_bin())
        .args(["resume", ckpt_path.to_str().unwrap(), "--min-epoch", "2"])
        .output()
        .unwrap();
    assert_eq!(
        resumed.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&resumed.stdout), expected_stdout);

    // 4. Stale split-brain epoch (--min-epoch 3 > epoch 2) -> rejected with exit 2 (Partitioned)
    let stale = Command::new(prpl_bin())
        .args(["resume", ckpt_path.to_str().unwrap(), "--min-epoch", "3"])
        .output()
        .unwrap();
    assert_eq!(stale.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&stale.stderr).contains("Partitioned"));

    // 5. Tampered frozen parent source -> SHA-256 mismatch rejected with exit 3
    fs::write(&node_b_prog, format!("{pipeline_src}\n// tampered\n")).unwrap();
    let tampered = Command::new(prpl_bin())
        .args(["resume", ckpt_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(tampered.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&tampered.stderr).contains("parent_sha256 mismatch"));
}

fn write_c11_checkpoint(dir: &std::path::Path) -> PathBuf {
    let ckpt_bin = dir.join("c11_task.prck");
    let writer_c = dir.join("emit_ckpt.c");
    let writer_exe = dir.join("emit_ckpt");
    let cluster_c =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/c11/prpl_cluster.c");

    fs::write(
        &writer_c,
        format!(
            r#"#include "{}"
int main(int argc, char **argv) {{
    (void)argc;
    uint8_t sha[32];
    for (size_t i = 0; i < 32u; ++i) sha[i] = (uint8_t)(i + 1u);
    int64_t acc = 777;
    prpl_otel_trace_ctx_t trace = {{1ull, 2ull, 3ull, 1u}};
    prpl_task_checkpoint_t ckpt;
    if (prpl_checkpoint_serialize(&ckpt, 9u, 4u, 5u, sha, trace, (const uint8_t *)&acc, (uint32_t)sizeof(acc)) != PRPL_NODE_OK) return 1;
    if (prpl_checkpoint_write_file(argv[1], &ckpt) != PRPL_NODE_OK) return 2;
    uint8_t full[PRPL_CKPT_MAX_REGION] = {{0}};
    if (prpl_checkpoint_serialize(&ckpt, 9u, 4u, 5u, sha, trace, full, sizeof(full)) != PRPL_NODE_OK) return 3;
    return prpl_checkpoint_write_file(argv[2], &ckpt) != PRPL_NODE_OK;
}}
"#,
            cluster_c.display()
        ),
    )
    .unwrap();

    let cc = Command::new("zig")
        .args([
            "cc",
            "-std=c11",
            "-O2",
            writer_c.to_str().unwrap(),
            "-lpthread",
            "-lrt",
            "-o",
            writer_exe.to_str().unwrap(),
        ])
        .output()
        .expect("compile C11 PRCK writer");
    assert!(
        cc.status.success(),
        "zig cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let run_w = Command::new(&writer_exe)
        .arg(ckpt_bin.to_str().unwrap())
        .arg(dir.join("full.prck"))
        .output()
        .unwrap();
    assert!(run_w.status.success());

    ckpt_bin
}

#[test]
fn task_12_3_prpl_resume_verifies_real_c11_binary_prck_checkpoint() {
    let dir = tempdir().unwrap();
    let ckpt_bin = write_c11_checkpoint(dir.path());
    let expected_bytes: Vec<u8> = (1u8..=32u8).collect();
    let expected_sha = hex_encode(&expected_bytes);
    let res = Command::new(prpl_bin())
        .args([
            "resume",
            ckpt_bin.to_str().unwrap(),
            "--min-epoch",
            "5",
            "--expect-sha256",
            &expected_sha,
        ])
        .output()
        .unwrap();
    assert_eq!(res.status.code(), Some(0));
    let out = String::from_utf8_lossy(&res.stdout);
    assert!(out.contains("Resumed PRCK checkpoint fn_id=9 state_id=4 epoch=5"));

    let original = fs::read(&ckpt_bin).unwrap();
    let resume = |bytes: &[u8], epoch: &str, digest: &str| {
        fs::write(&ckpt_bin, bytes).unwrap();
        Command::new(prpl_bin())
            .arg("resume")
            .arg(&ckpt_bin)
            .args(["--min-epoch", epoch, "--expect-sha256", digest])
            .output()
            .unwrap()
    };
    for size in [4, 19, 20, 91, 92, 99] {
        let out = resume(&original[..size], "5", &expected_sha);
        assert_eq!(out.status.code(), Some(3), "{size} {out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("CorruptCheckpoint"));
    }
    let mut oversized = original.clone();
    oversized.resize(92 + 4097, 0);
    oversized[16..20].copy_from_slice(&4097_u32.to_le_bytes());
    let out = resume(&oversized, "5", &expected_sha);
    assert_eq!(out.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid region_len"));
    let full = fs::read(dir.path().join("full.prck")).unwrap();
    assert_eq!(&full[16..20], &4096_u32.to_le_bytes());
    assert!(resume(&full, "5", &expected_sha).status.success());
    assert_eq!(resume(&original, "6", &expected_sha).status.code(), Some(2));
    assert_eq!(
        resume(&original, "4", &"0".repeat(64)).status.code(),
        Some(3)
    );
    verify_corrupt_regions(&original, |data| resume(data, "5", &expected_sha));
    assert_eq!(resume(&original, "5", &expected_sha).stdout, res.stdout);
}

fn verify_corrupt_regions(original: &[u8], resume: impl Fn(&[u8]) -> std::process::Output) {
    // Change the serialized trace context and the first region byte independently.
    for offset in [56, 92] {
        let mut corrupt = original.to_vec();
        corrupt[offset] ^= 0xFF;
        let out = resume(&corrupt);
        assert_eq!(out.status.code(), Some(3));
        assert!(String::from_utf8_lossy(&out.stderr).contains("CorruptCheckpoint"));
    }
}

#[test]
fn keyed_resume_uses_only_verified_state_and_never_falls_back_to_crc() {
    let dir = tempdir().unwrap();
    let source = "fn step(x: int): int { return x + 10 }\n";
    fs::write(dir.path().join("step.prpl"), source).unwrap();
    let path = dir.path().join("state.json");
    // Independent HMAC-SHA256 vector for the canonical header and decimal region.
    let original = serde_json::json!({
        "fn_id": 9, "state_id": 4, "epoch": 5,
        "parent_sha256": sha256_hex(source.as_bytes()),
        "program_path": "step.prpl", "resume_fn": "step",
        "region_pages": 42, "state_json": 42,
        "checksum": fnv1a_32(b"42") ^ 9 ^ 4 ^ 5,
        "integrity_sha256": "ef0b8acafdc280c298af4c98ad3180b22e7bb6ab7651fbc39f3c1356c88ab2e5"
    });
    let resume = |value: &serde_json::Value, key: &str| {
        fs::write(&path, value.to_string()).unwrap();
        Command::new(prpl_bin())
            .arg("resume")
            .arg(&path)
            .env(prpl_constants::env::CHECKPOINT_KEY, key)
            .output()
            .unwrap()
    };
    for field in ["state_json", "region_pages", "integrity_sha256", "checksum"] {
        let mut changed = original.clone();
        changed[field] = 999.into();
        let out = resume(&changed, "test-only");
        assert_eq!(out.status.code(), Some(3), "{field} {out:?}");
        assert!(out.stdout.is_empty());
    }
    let mut unsigned = original.clone();
    unsigned.as_object_mut().unwrap().remove("integrity_sha256");
    assert_eq!(resume(&unsigned, "test-only").status.code(), Some(3));
    assert_eq!(resume(&original, "wrong").status.code(), Some(3));
    let restored = resume(&original, "test-only");
    assert!(restored.status.success(), "{restored:?}");
    assert_eq!(restored.stdout, b"52\n");
    let legacy = resume(&unsigned, "");
    assert!(legacy.status.success(), "{legacy:?}");
    assert_eq!(legacy.stdout, restored.stdout);
}

#[cfg(target_os = "linux")]
#[path = "support/checkpoint_crash.rs"]
mod checkpoint_crash;
