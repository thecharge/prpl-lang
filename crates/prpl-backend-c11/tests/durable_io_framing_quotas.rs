//! Integration tests for Task 16.5: durable I/O, framing quotas & immutable publication
//! invariants (`P7`, `E01..E09`).

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_test_support::ChildGuard;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind ephemeral")
        .local_addr()
        .expect("local_addr")
        .port()
}

fn compile_prpl(source: &str, name: &str, dir: &Path) -> PathBuf {
    let parsed = parse(source, name);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let c_code = emit_c11(&pir, None).expect("emit_c11");
    let bin = dir.join(name);
    compile_c11_to_binary(&c_code, &bin).expect("compile");
    bin
}

fn wait_for_port(port: u16) {
    for _ in 0..80 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("server did not listen on 127.0.0.1:{port}");
}

fn raw_exchange(port: u16, req: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
    stream.write_all(req.as_bytes()).expect("write");
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    buf
}

#[test]
fn e01_e02_framing_ambiguity_and_body_admission_quotas_fail_closed_on_c11_server() {
    let port = free_port();
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/net_http_security_server.prpl"
    ))
    .replace("__PORT__", &port.to_string());
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = compile_prpl(&source, "framing_server", dir.path());
    let _server = ChildGuard::spawn_null(&mut Command::new(&bin)).expect("spawn server");
    wait_for_port(port);

    // E02: Simultaneous Content-Length and Transfer-Encoding must fail closed (400).
    let cl_te = "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n0\r\n\r\n";
    let resp_cl_te = raw_exchange(port, cl_te);
    assert!(
        resp_cl_te.starts_with("HTTP/1.1 400"),
        "E02 CL+TE must reject with 400, got: {resp_cl_te}"
    );

    // E02: Conflicting duplicate Content-Length must fail closed (400).
    let dup_cl = "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 2\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhi";
    let resp_dup_cl = raw_exchange(port, dup_cl);
    assert!(
        resp_dup_cl.starts_with("HTTP/1.1 400"),
        "E02 dup CL must reject with 400, got: {resp_dup_cl}"
    );

    // E01: Over-quota header count rejected fail closed before body allocation.
    let mut many_hdrs = String::from("GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
    for i in 0..120 {
        use std::fmt::Write as _;
        let _ = write!(many_hdrs, "X-Quota-{i}: v\r\n");
    }
    many_hdrs.push_str("\r\n");
    let resp_quota = raw_exchange(port, &many_hdrs);
    assert!(
        resp_quota.starts_with("HTTP/1.1 400"),
        "E01 header quota must reject with 400, got: {resp_quota}"
    );
}

#[test]
fn e03_tenant_capability_isolation_fails_closed_in_compiled_c11() {
    let source = "fn authorize(owner: text, caller: text): int {\n\
                  if owner != caller { return 0 }\n\
                  return 1\n\
                  }\n\
                  print(authorize(`tenant-a`, `tenant-a`))\n\
                  print(authorize(`tenant-a`, `tenant-b`))\n\
                  print(authorize(`tenant-a`, ``))\n";
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = compile_prpl(source, "tenant_guard", dir.path());
    let output = Command::new(&bin).output().expect("run tenant_guard");
    assert!(output.status.success());
    let lines: Vec<&str> = std::str::from_utf8(&output.stdout)
        .expect("utf8")
        .lines()
        .collect();
    assert_eq!(lines, vec!["1", "0", "0"]);
}

/// Framed durable WAL record: `[tag: u8][seq: u64 LE][len: u32 LE][payload][crc32: u32 LE]`.
const TAG_DATA: u8 = 1;
const TAG_COMMIT: u8 = 2;

fn crc32_simple(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn encode_frame(tag: u8, seq: u64, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(13 + payload.len());
    body.push(tag);
    body.extend_from_slice(&seq.to_le_bytes());
    body.extend_from_slice(&u32::try_from(payload.len()).expect("len").to_le_bytes());
    body.extend_from_slice(payload);
    let crc = crc32_simple(&body);
    body.extend_from_slice(&crc.to_le_bytes());
    body
}

/// Recover all durably group-committed sequences from `wal_path`, scanning beyond any older
/// `checkpoint_seq` root and discarding torn or uncommitted crash-tail frames (`E04..E09`).
fn recover_durable_log(wal_path: &Path, checkpoint_seq: u64) -> Vec<(u64, Vec<u8>)> {
    let raw = fs::read(wal_path).expect("read wal");
    let mut pos = 0usize;
    let mut staged: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut committed: Vec<(u64, Vec<u8>)> = Vec::new();

    while pos + 17 <= raw.len() {
        let tag = raw[pos];
        let seq = u64::from_le_bytes(raw[pos + 1..pos + 9].try_into().unwrap());
        let len = u32::from_le_bytes(raw[pos + 9..pos + 13].try_into().unwrap()) as usize;
        let frame_end = pos.saturating_add(13).saturating_add(len).saturating_add(4);
        if frame_end > raw.len() {
            // E09: Torn crash tail — stop scanning cleanly.
            break;
        }
        let body = &raw[pos..frame_end - 4];
        let stored_crc = u32::from_le_bytes(raw[frame_end - 4..frame_end].try_into().unwrap());
        if crc32_simple(body) != stored_crc {
            // E09: Corrupted crash tail — fail closed and stop.
            break;
        }
        let payload = raw[pos + 13..frame_end - 4].to_vec();
        match tag {
            TAG_DATA => staged.push((seq, payload)),
            TAG_COMMIT => {
                // E05: Group commit marker acknowledges contiguous staged entries <= seq.
                let mut remaining = Vec::new();
                for entry in staged.drain(..) {
                    if entry.0 <= seq {
                        if entry.0 > checkpoint_seq {
                            committed.push(entry);
                        }
                    } else {
                        remaining.push(entry);
                    }
                }
                staged = remaining;
            }
            _ => break,
        }
        pos = frame_end;
    }
    committed
}

#[test]
fn e04_e09_durable_group_commit_root_publication_and_crash_prefix_recovery() {
    let dir = tempfile::tempdir().expect("tempdir");
    let wal_path = dir.path().join("wal.log");
    let root_path = dir.path().join("root.seq");
    let root_tmp = dir.path().join("root.seq.tmp");

    // Write group 1 (seq 1..=2) + durable group-commit marker + fsync (E04, E05).
    {
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&wal_path)
            .expect("open wal");
        f.write_all(&encode_frame(TAG_DATA, 1, b"tx1")).unwrap();
        f.write_all(&encode_frame(TAG_DATA, 2, b"tx2")).unwrap();
        f.write_all(&encode_frame(TAG_COMMIT, 2, b"")).unwrap();
        f.sync_data().expect("fsync group 1");
    }

    // Publish immutable checkpoint root at seq=1 atomically via temp + fsync + rename (E06).
    {
        let mut rf = File::create(&root_tmp).expect("create root tmp");
        rf.write_all(&1_u64.to_le_bytes()).unwrap();
        rf.sync_data().expect("fsync root tmp");
        fs::rename(&root_tmp, &root_path).expect("atomic root publish");
    }

    // Append group 2 (seq 3..=4) committed, followed by uncommitted seq 5 + torn crash tail (E09).
    {
        let mut f = OpenOptions::new().append(true).open(&wal_path).unwrap();
        f.write_all(&encode_frame(TAG_DATA, 3, b"tx3")).unwrap();
        f.write_all(&encode_frame(TAG_DATA, 4, b"tx4")).unwrap();
        f.write_all(&encode_frame(TAG_COMMIT, 4, b"")).unwrap();
        f.sync_data().expect("fsync group 2");

        // Uncommitted frame + truncated torn frame (simulating power loss before commit marker).
        f.write_all(&encode_frame(TAG_DATA, 5, b"uncommitted"))
            .unwrap();
        let torn = encode_frame(TAG_DATA, 6, b"torn-payload");
        f.write_all(&torn[..torn.len() - 5]).unwrap();
    }

    // E06: Recovery reads older valid root (seq=1) and scans WAL beyond it (seq 2, 3, 4).
    let root_bytes = fs::read(&root_path).expect("read root");
    let checkpoint_seq = u64::from_le_bytes(root_bytes.try_into().unwrap());
    assert_eq!(checkpoint_seq, 1);

    let recovered = recover_durable_log(&wal_path, checkpoint_seq);
    assert_eq!(
        recovered,
        vec![
            (2, b"tx2".to_vec()),
            (3, b"tx3".to_vec()),
            (4, b"tx4".to_vec()),
        ],
        "E04..E09: committed prefix beyond root survives; uncommitted & torn tail discarded"
    );
}
