//! End-to-end differential VM, C11, and LLVM tests for native-socket `std/db`:
//! `PostgreSQL` v3 wire protocol (Startup, Cleartext auth, Simple Query, Extended Query
//! with bound params, `RowDescription`, `DataRow`, `CommandComplete`) and Redis RESP2 sockets.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::thread;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn pg_frame(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 5);
    out.push(tag);
    let len = u32::try_from(payload.len() + 4).unwrap();
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn pg_row_desc(cols: &[&str]) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&u16::try_from(cols.len()).unwrap().to_be_bytes());
    for col in cols {
        p.extend_from_slice(col.as_bytes());
        p.push(0);
        p.extend_from_slice(&[0u8; 18]);
    }
    pg_frame(b'T', &p)
}

fn pg_data_row(vals: &[&str]) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&u16::try_from(vals.len()).unwrap().to_be_bytes());
    for v in vals {
        p.extend_from_slice(&i32::try_from(v.len()).unwrap().to_be_bytes());
        p.extend_from_slice(v.as_bytes());
    }
    pg_frame(b'D', &p)
}

fn spawn_pg_wire_server(expected_conns: usize) -> (u16, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind pg mock");
    let port = listener.local_addr().expect("addr").port();
    let handle = thread::spawn(move || {
        for _ in 0..expected_conns {
            let Ok((mut s, _)) = listener.accept() else {
                break;
            };
            let mut len_buf = [0u8; 4];
            if s.read_exact(&mut len_buf).is_err() {
                continue;
            }
            let slen = u32::from_be_bytes(len_buf) as usize;
            let mut startup = vec![0u8; slen.saturating_sub(4)];
            let _ = s.read_exact(&mut startup);
            // Request cleartext password (auth code 3)
            let _ = s.write_all(&pg_frame(b'R', &3_u32.to_be_bytes()));
            let mut hdr = [0u8; 5];
            if s.read_exact(&mut hdr).is_err() {
                continue;
            }
            let plen = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
            let mut pw = vec![0u8; plen.saturating_sub(4)];
            let _ = s.read_exact(&mut pw);
            let _ = s.write_all(&pg_frame(b'R', &0_u32.to_be_bytes()));
            let _ = s.write_all(&pg_frame(b'Z', b"I"));
            // Read query or extended Parse..Sync
            let mut saw_extended = false;
            loop {
                if s.read_exact(&mut hdr).is_err() {
                    break;
                }
                let flen = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
                let mut body = vec![0u8; flen.saturating_sub(4)];
                let _ = s.read_exact(&mut body);
                if hdr[0] == b'Q' {
                    let sql = String::from_utf8_lossy(&body);
                    if sql.starts_with("INSERT") {
                        let _ = s.write_all(&pg_frame(b'C', b"INSERT 0 2\0"));
                    } else {
                        let _ = s.write_all(&pg_row_desc(&["id", "name"]));
                        let _ = s.write_all(&pg_data_row(&["1", "ada"]));
                        let _ = s.write_all(&pg_frame(b'C', b"SELECT 1\0"));
                    }
                    let _ = s.write_all(&pg_frame(b'Z', b"I"));
                    break;
                }
                if hdr[0] == b'P' {
                    saw_extended = true;
                }
                if hdr[0] == b'S' && saw_extended {
                    let _ = s.write_all(&pg_row_desc(&["id", "status"]));
                    let _ = s.write_all(&pg_data_row(&["42", "committed"]));
                    let _ = s.write_all(&pg_frame(b'C', b"SELECT 1\0"));
                    let _ = s.write_all(&pg_frame(b'Z', b"I"));
                    break;
                }
            }
        }
    });
    (port, handle)
}

fn spawn_redis_wire_server(expected_conns: usize) -> (u16, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind redis mock");
    let port = listener.local_addr().expect("addr").port();
    let handle = thread::spawn(move || {
        for _ in 0..expected_conns {
            let Ok((mut s, _)) = listener.accept() else {
                break;
            };
            let mut reader = BufReader::new(s.try_clone().expect("clone"));
            let mut hdr = String::new();
            let _ = reader.read_line(&mut hdr);
            let n: usize = hdr.trim().trim_start_matches('*').parse().unwrap_or(0);
            let mut parts = Vec::new();
            for _ in 0..n {
                let mut l = String::new();
                let _ = reader.read_line(&mut l);
                let blen: usize = l.trim().trim_start_matches('$').parse().unwrap_or(0);
                let mut buf = vec![0u8; blen + 2];
                let _ = reader.read_exact(&mut buf);
                parts.push(String::from_utf8_lossy(&buf[..blen]).into_owned());
            }
            let reply = match parts.first().map(String::as_str) {
                Some("PING") => "+PONG\r\n",
                Some("INCR") => ":7\r\n",
                Some("GET") => "$5\r\nhello\r\n",
                _ => "-ERR unknown\r\n",
            };
            let _ = s.write_all(reply.as_bytes());
        }
    });
    (port, handle)
}

fn run_prpl(source: &str, mode: &[&str]) -> String {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    std::fs::write(&file, source).expect("write prpl");
    let out = Command::new(prpl_bin())
        .arg("run")
        .args(mode)
        .arg(&file)
        .output()
        .expect("run prpl");
    assert!(
        out.status.success(),
        "prpl run {:?} failed:\nstdout:\n{}\nstderr:\n{}",
        mode,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8(out.stdout).expect("utf8 stdout")
}

#[test]
fn std_db_postgres_v3_and_redis_resp2_match_across_vm_c11_and_llvm() {
    // 3 PG conns + 3 Redis conns per backend * 3 backends = 9 each
    let (pg_port, pg_handle) = spawn_pg_wire_server(9);
    let (rd_port, rd_handle) = spawn_redis_wire_server(9);
    let program = format!(
        r#"
use "std/db"

fn main() {{
    let dsn = "postgres://prpl:secret@127.0.0.1:{pg_port}/app"
    let r1 = db.query(dsn, "SELECT id, name FROM users") or exit "q1 failed"
    let r2 = db.query_with(dsn, "SELECT id, status FROM jobs WHERE id = $1", [42]) or exit "q2 failed"
    let n = db.exec(dsn, "INSERT INTO jobs VALUES (1), (2)") or exit "exec failed"
    let rd = "redis://127.0.0.1:{rd_port}"
    let pong = db.redis(rd, ["PING"]) or exit "ping failed"
    let cnt = db.redis(rd, ["INCR", "hits"]) or exit "incr failed"
    let val = db.redis(rd, ["GET", "k"]) or exit "get failed"
    print("{{r1[0].id}}|{{r1[0].name}}|{{r2[0].id}}|{{r2[0].status}}|{{n}}|{{pong}}|{{cnt}}|{{val}}")
}}
"#
    );
    let expected = "1|ada|42|committed|2|PONG|7|hello\n";
    assert_eq!(run_prpl(&program, &["--vm"]), expected, "VM mismatch");
    assert_eq!(run_prpl(&program, &[]), expected, "C11 mismatch");

    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("db_llvm");
    std::fs::write(&file, &program).expect("write prpl");
    let build = Command::new(prpl_bin())
        .args(["build", "--backend", "llvm"])
        .arg(&file)
        .arg("-o")
        .arg(&llvm_bin)
        .output()
        .expect("llvm build");
    assert!(
        build.status.success(),
        "LLVM build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&llvm_bin).output().expect("run llvm");
    assert!(run.status.success());
    assert_eq!(String::from_utf8(run.stdout).expect("utf8"), expected);
    pg_handle.join().expect("pg thread");
    rd_handle.join().expect("redis thread");
}
