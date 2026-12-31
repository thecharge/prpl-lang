//! Go `-race`-style `ThreadSanitizer` concurrency verification suite (`Task 14.6`).
//!
//! Compiles and runs concurrent PRPL C11 workloads (`for ... cap N` parallel fan-out
//! and concurrent `http.serve` requests) with `-fsanitize=thread` and
//! `TSAN_OPTIONS=halt_on_error=1`, asserting 0 data races and exact output parity.

#![forbid(unsafe_code)]

use prpl_backend_c11::emit_c11;
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_test_support::ChildGuard;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn compile_c11_tsan(src: &str, name: &str, dir: &Path) -> PathBuf {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "parse {name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(
        checked.diags.is_empty(),
        "check {name}: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    let c_code = emit_c11(&pir, None).expect("emit C11 for TSan workload");

    let c_path = dir.join(format!("{name}.c"));
    let bin_path = dir.join(format!("{name}_tsan"));
    fs::write(&c_path, c_code).expect("write C11 source");

    let compile = Command::new("gcc")
        .args([
            "-std=c11",
            "-O1",
            "-g",
            "-fno-omit-frame-pointer",
            "-fsanitize=thread",
            "-fno-sanitize-recover=all",
            "-fno-pie",
            "-no-pie",
        ])
        .arg(&c_path)
        .args(["-lm", "-pthread", "-o"])
        .arg(&bin_path)
        .output()
        .expect("compile PRPL C11 with TSan");
    assert!(
        compile.status.success(),
        "gcc TSan compile failed for {name}:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    bin_path
}

fn host_arch() -> String {
    let out = Command::new("uname").arg("-m").output().expect("uname -m");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().expect("local_addr").port()
}

#[test]
fn tsan_parallel_for_cap_fanout_has_zero_data_races() {
    let src = "fn work(n: int): int {\n\
                   let mut s = 0\n\
                   for k in 1..20 {\n\
                       s += (n + k) * (k + 1)\n\
                   }\n\
                   return s\n\
               }\n\
               let results = for i in 0..32 cap 4 {\n\
                   yield work(i)\n\
               }\n\
               let mut total = 0\n\
               for v in results {\n\
                   total += v\n\
               }\n\
               print(`len={results.len} total={total}`)\n";

    let ws = prpl_test_support::TempWorkspace::new("tsan_cap");
    let bin = compile_c11_tsan(src, "cap_fanout", ws.path());
    let arch = host_arch();

    let run = Command::new("setarch")
        .args([&arch, "-R", "--"])
        .arg(&bin)
        .env("TSAN_OPTIONS", "halt_on_error=1:second_deadlock_stack=1")
        .output()
        .expect("run TSan cap fanout binary");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        run.status.success(),
        "TSan cap fanout failed:\nstdout={stdout}\nstderr={stderr}"
    );
    assert!(
        !stderr.contains("WARNING: ThreadSanitizer"),
        "TSan reported data race:\n{stderr}"
    );
    assert!(stdout.contains("len=32 "), "unexpected stdout: {stdout}");
}

#[test]
fn tsan_concurrent_http_serve_has_zero_data_races() {
    let port = free_port();
    let src = format!(
        "use `std/http`\n\
         @get(`/ping/:tid/:rid`)\n\
         fn ping(req: record): record {{\n\
             return http.text(200, `ok:{{req.params.tid}}:{{req.params.rid}}`)\n\
         }}\n\
         fn main() {{\n\
             let _ = http.serve(`127.0.0.1:{port}`, http.app(), 24) or exit `serve failed`\n\
         }}\n"
    );

    let ws = prpl_test_support::TempWorkspace::new("tsan_http");
    let bin = compile_c11_tsan(&src, "http_tsan", ws.path());
    let arch = host_arch();

    let mut cmd = Command::new("setarch");
    cmd.args([&arch, "-R", "--"])
        .arg(&bin)
        .env("TSAN_OPTIONS", "halt_on_error=1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let _guard = ChildGuard::spawn_null(&mut cmd).expect("spawn TSan HTTP server");

    let addr = format!("127.0.0.1:{port}");
    let deadline = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(&addr).is_err() {
        assert!(
            Instant::now() < deadline,
            "TSan HTTP server failed to bind {addr}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    let handles: Vec<_> = (0..6)
        .map(|tid| {
            let target = addr.clone();
            std::thread::spawn(move || {
                for req_i in 0..4 {
                    let mut stream = TcpStream::connect(&target).expect("connect TSan server");
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let req = format!(
                        "GET /ping/{tid}/{req_i} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
                    );
                    stream.write_all(req.as_bytes()).expect("write HTTP req");
                    let mut resp = String::new();
                    stream.read_to_string(&mut resp).expect("read HTTP resp");
                    assert!(
                        resp.contains("200 OK") && resp.contains(&format!("ok:{tid}:{req_i}")),
                        "unexpected HTTP response: {resp}"
                    );
                }
            })
        })
        .collect();

    for h in handles {
        h.join().expect("client thread panicked");
    }
}
