//! End-to-end differential VM, C11, and LLVM tests for WHATWG Fetch (`http.fetch` and
//! `http.fetch_stream`): `ok`, `status`, `status_text`, `redirected`, `url`, POST headers/body,
//! redirect modes (`follow`, `manual`, `error`), and streamed lines.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::thread;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn spawn_test_server(expected_requests: usize) -> (u16, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().expect("addr").port();
    let handle = thread::spawn(move || {
        for _ in 0..expected_requests {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first = req.lines().next().unwrap_or("");
            let resp = if first.starts_with("GET /ok ") {
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello".to_owned()
            } else if first.starts_with("GET /old ") {
                "HTTP/1.1 302 Found\r\nLocation: /ok\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
            } else if first.starts_with("POST /echo ") {
                let body = req.split_once("\r\n\r\n").map_or("", |(_, b)| b);
                let out = format!("echo:{body}");
                format!(
                    "HTTP/1.1 201 Created\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}",
                    out.len()
                )
            } else if first.starts_with("GET /stream ") {
                let payload = "line-1\nline-2\nline-3\n";
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                )
            } else {
                "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope"
                    .to_owned()
            };
            let _ = stream.write_all(resp.as_bytes());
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
fn whatwg_fetch_and_fetch_stream_match_across_vm_c11_and_llvm() {
    // 7 requests per run * 3 backends (VM, C11, LLVM) = 21 requests
    let (port, handle) = spawn_test_server(21);
    let program = format!(
        r"
use `std/http`

fn main() {{
    let base = `http://127.0.0.1:{port}`
    let r1 = http.fetch(`{{base}}/ok`) or exit `r1 failed`
    let r2 = http.fetch(`{{base}}/echo`, {{ method: `POST`, body: `prpl` }}) or exit `r2 failed`
    let r3 = http.fetch(`{{base}}/old`, {{ redirect: `follow` }}) or exit `r3 failed`
    let r4 = http.fetch(`{{base}}/old`, {{ redirect: `manual` }}) or exit `r4 failed`
    let r5_err = is_err(http.fetch(`{{base}}/old`, {{ redirect: `error` }}))
    let lines = http.fetch_stream(`{{base}}/stream`) or exit `stream failed`
    print(`{{r1.ok}}|{{r1.status}}|{{r1.status_text}}|{{r1.redirected}}|{{r1.body}}`)
    print(`{{r2.ok}}|{{r2.status}}|{{r2.status_text}}|{{r2.body}}`)
    print(`{{r3.ok}}|{{r3.status}}|{{r3.redirected}}|{{r3.body}}`)
    print(`{{r4.ok}}|{{r4.status}}|{{r4.redirected}}|{{r5_err}}`)
    print(collect(lines))
}}
"
    );
    let expected = "\
true|200|OK|false|hello
true|201|Created|echo:prpl
true|200|true|hello
false|302|false|true
[\"line-1\", \"line-2\", \"line-3\"]
";
    assert_eq!(run_prpl(&program, &["--vm"]), expected, "VM mismatch");
    assert_eq!(run_prpl(&program, &[]), expected, "C11 mismatch");

    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("main.prpl");
    let llvm_bin = dir.path().join("fetch_llvm");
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
    handle.join().expect("server thread");
}
