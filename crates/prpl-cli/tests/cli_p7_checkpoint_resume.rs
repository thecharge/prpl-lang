//! Pause-migrate-resume parity and C11 binary `PRCK` checkpoint verification tests (`Task 12.3`).

use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tempfile::tempdir;

fn prpl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prpl"))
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

#[test]
fn task_12_3_prpl_resume_verifies_real_c11_binary_prck_checkpoint() {
    let dir = tempdir().unwrap();
    let ckpt_bin = dir.path().join("c11_task.prck");
    let writer_c = dir.path().join("emit_ckpt.c");
    let writer_exe = dir.path().join("emit_ckpt");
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
    return 0;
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
        .output()
        .unwrap();
    assert!(run_w.status.success());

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

    // Flip 1 byte in region payload -> CorruptCheckpoint (exit 3)
    let mut raw = fs::read(&ckpt_bin).unwrap();
    raw[92] ^= 0xFF;
    fs::write(&ckpt_bin, &raw).unwrap();
    let corrupt = Command::new(prpl_bin())
        .args(["resume", ckpt_bin.to_str().unwrap(), "--min-epoch", "5"])
        .output()
        .unwrap();
    assert_eq!(corrupt.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&corrupt.stderr).contains("CorruptCheckpoint"));
}
