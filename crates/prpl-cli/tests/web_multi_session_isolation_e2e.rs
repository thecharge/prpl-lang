//! End-to-end verification of multi-session web isolation, cross-program
//! memory non-interference, Z3 formal proofs, and zero-leak arena accounting.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().unwrap().port()
}

fn http_request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect server");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set timeout");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(tok) = token {
        req.push_str("x-session-token: ");
        req.push_str(tok);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    req.push_str(body);
    stream.write_all(req.as_bytes()).expect("write request");
    let mut resp = String::new();
    stream.read_to_string(&mut resp).expect("read response");
    let (head, resp_body) = resp.split_once("\r\n\r\n").unwrap_or((&resp, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, resp_body.to_owned())
}

fn wait_for_health(port: u16) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = s
                .write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
            let mut buf = String::new();
            let _ = s.read_to_string(&mut buf);
            if buf.contains("200 OK") {
                return;
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("server on port {port} did not become healthy in time");
}

fn build_c11(src: &Path, out: &Path) {
    let out_cmd = Command::new(prpl_bin())
        .args(["build", "--backend", "c11", "-o"])
        .arg(out)
        .arg(src)
        .output()
        .expect("invoke prpl build");
    assert!(
        out_cmd.status.success(),
        "C11 build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out_cmd.stdout),
        String::from_utf8_lossy(&out_cmd.stderr)
    );
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn web_multi_session_z3_proofs_and_vm_c11_parity() {
    let src = repo_root().join("examples/web_multi_session/main.prpl");

    let prove = Command::new(prpl_bin())
        .args(["prove"])
        .arg(&src)
        .output()
        .expect("run prpl prove");
    let prove_out = String::from_utf8_lossy(&prove.stdout);
    assert!(
        prove.status.success() && prove_out.contains("3 proved, 0 not proved"),
        "Z3 proofs failed:\nstdout: {prove_out}\nstderr: {}",
        String::from_utf8_lossy(&prove.stderr)
    );

    let test_out = Command::new(prpl_bin())
        .args(["test"])
        .arg(&src)
        .output()
        .expect("run prpl test");
    assert!(
        test_out.status.success(),
        "prpl test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );

    let vm = Command::new(prpl_bin())
        .args(["run", "--vm"])
        .arg(&src)
        .arg("--demo")
        .output()
        .expect("run vm demo");
    assert!(
        vm.status.success(),
        "VM demo failed: {}",
        String::from_utf8_lossy(&vm.stderr)
    );

    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("web_ms_demo");
    build_c11(&src, &bin);
    let c11 = Command::new(&bin)
        .arg("--demo")
        .output()
        .expect("run c11 demo");
    assert!(
        c11.status.success(),
        "C11 demo failed: {}",
        String::from_utf8_lossy(&c11.stderr)
    );

    let vm_stdout = String::from_utf8_lossy(&vm.stdout).trim().to_owned();
    let c11_stdout = String::from_utf8_lossy(&c11.stdout).trim().to_owned();
    assert_eq!(
        vm_stdout, c11_stdout,
        "VM and C11 demo outputs must match byte-for-byte"
    );
    assert!(
        c11_stdout.contains("multi_session_ok=true") && c11_stdout.contains("delta_bytes=0"),
        "expected zero-leak multi-session output, got: {c11_stdout}"
    );
}

fn run_session_worker(
    port: u16,
    id: String,
    tok: String,
    own_prefix: &'static str,
    other_prefix: &'static str,
) -> (String, String) {
    for i in 0..20 {
        let payload = format!(r#"{{"payload":"{own_prefix}-{i}","rounds":30,"payload_kb":16}}"#);
        let (st, body) = http_request(
            port,
            "POST",
            &format!("/sessions/{id}/work"),
            Some(&tok),
            &payload,
        );
        assert_eq!(st, 200, "{own_prefix} work failed: {body}");
        assert!(
            !body.contains(other_prefix),
            "{other_prefix} leaked into {own_prefix}: {body}"
        );
    }
    (id, tok)
}

#[test]
fn web_multi_session_live_http_isolation_and_zero_leak() {
    let src = repo_root().join("examples/web_multi_session/main.prpl");
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("web_ms_srv");
    build_c11(&src, &bin);

    let port = free_port();
    let child = Command::new(&bin)
        .args([&format!("127.0.0.1:{port}"), "0"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn http server");
    let _guard = ChildGuard(child);
    wait_for_health(port);

    let (st_a, body_a) = http_request(
        port,
        "POST",
        "/sessions",
        None,
        r#"{"tenant":"alpha","budget_kb":512}"#,
    );
    let (st_b, body_b) = http_request(
        port,
        "POST",
        "/sessions",
        None,
        r#"{"tenant":"beta","budget_kb":512}"#,
    );
    assert_eq!((st_a, st_b), (201, 201));
    let sa: serde_json::Value = serde_json::from_str(&body_a).expect("parse session A");
    let sb: serde_json::Value = serde_json::from_str(&body_b).expect("parse session B");
    let id_a = sa["id"].as_str().unwrap().to_owned();
    let tok_a = sa["token"].as_str().unwrap().to_owned();
    let id_b = sb["id"].as_str().unwrap().to_owned();
    let tok_b = sb["token"].as_str().unwrap().to_owned();

    let t_a =
        thread::spawn(move || run_session_worker(port, id_a, tok_a, "alpha-data", "beta-data"));
    let t_b =
        thread::spawn(move || run_session_worker(port, id_b, tok_b, "beta-data", "alpha-data"));
    let (id_a, tok_a) = t_a.join().expect("thread A");
    let (_id_b, tok_b) = t_b.join().expect("thread B");

    let (st_hijack, _) = http_request(port, "GET", &format!("/sessions/{id_a}"), Some(&tok_b), "");
    assert_eq!(st_hijack, 403, "session B must not read session A");
    let (st_owner, _) = http_request(port, "GET", &format!("/sessions/{id_a}"), Some(&tok_a), "");
    assert_eq!(st_owner, 200, "session A owner read succeeds");

    let (st_audit, audit_body) = http_request(port, "GET", "/isolation/audit", None, "");
    assert_eq!(st_audit, 200);
    let audit: serde_json::Value = serde_json::from_str(&audit_body).expect("parse audit");
    assert_eq!(audit["prog_a_oom_contained"], true);
    assert_eq!(audit["prog_b_ok"], true);

    let (st_health, health_body) = http_request(port, "GET", "/health", None, "");
    assert_eq!(st_health, 200);
    let health: serde_json::Value = serde_json::from_str(&health_body).expect("parse health");
    let mem_used = health["mem_used"].as_i64().unwrap_or(i64::MAX);
    assert!(
        mem_used < 1_048_576,
        "expected bounded mem_used < 1MB after 40+ sessions, got {mem_used}"
    );
}

#[test]
fn cross_program_memory_isolation_under_spill_forbid() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pkg_a = dir.path().join("prog_a");
    let pkg_b = dir.path().join("prog_b");
    std::fs::create_dir_all(&pkg_a).unwrap();
    std::fs::create_dir_all(&pkg_b).unwrap();
    let manifest = repo_root().join("examples/web_multi_session/pkg.toml");
    std::fs::copy(&manifest, pkg_a.join("pkg.toml")).unwrap();
    std::fs::copy(&manifest, pkg_b.join("pkg.toml")).unwrap();
    std::fs::write(
        pkg_a.join("main.prpl"),
        "use `std/mem`\nlet oom = mem.limit(64<KB>) { let b = fill(100_000, 9)\n return len(b) } or -1\nassert(oom == -1)\nprint(`prog_a_contained=true`)\n",
    )
    .unwrap();
    std::fs::write(
        pkg_b.join("main.prpl"),
        "use `std/mem`\nlet base = mem.used()\nfor i in 0..30 { let v = mem.limit(1<MB>) { let buf = fill(1024, i)\n return buf[0] } or -1\n assert(v == i) }\nlet delta = mem.used() - base\nassert(delta == 0, `zero leak across 30 scopes`)\nprint(`prog_b_delta={delta}`)\n",
    )
    .unwrap();

    let bin_a = dir.path().join("bin_a");
    let bin_b = dir.path().join("bin_b");
    build_c11(&pkg_a.join("main.prpl"), &bin_a);
    build_c11(&pkg_b.join("main.prpl"), &bin_b);

    let ha = thread::spawn(move || Command::new(&bin_a).output().expect("run prog_a"));
    let hb = thread::spawn(move || Command::new(&bin_b).output().expect("run prog_b"));
    let oa = ha.join().unwrap();
    let ob = hb.join().unwrap();
    assert!(
        oa.status.success()
            && String::from_utf8_lossy(&oa.stdout).contains("prog_a_contained=true")
    );
    assert!(ob.status.success() && String::from_utf8_lossy(&ob.stdout).contains("prog_b_delta=0"));
}
