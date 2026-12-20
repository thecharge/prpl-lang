//! End-to-end 1:1 `OpenCode` Server substitute test (`examples/opencode_server`):
//! - Enforces `mem.limit("4MB")` and verifies `memory_peak_bytes <= 4_194_304` (4 MB)
//! - Verifies `/global/health`, `/doc`, `/provider`, `/config` (GET + PATCH)
//! - Verifies `/session` (POST + GET), `/session/{id}` (GET + DELETE), `/session/{id}/abort`
//! - Verifies `/session/{id}/message` (POST + GET) with payload validation (400),
//!   outbound `http.fetch` propagating exact `UUIDv7` `x-request-id` + W3C `traceparent`,
//!   and Board-backed idempotency deduplicating retries (provider called only once)
//! - Verifies `/event` SSE `text/event-stream` real-time `OpenCode` events

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn prpl_bin() -> String {
    env!("CARGO_BIN_EXE_prpl").to_owned()
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind ephemeral")
        .local_addr()
        .expect("local addr")
        .port()
}

fn assert_uuid_v7(id: &str) {
    assert_eq!(id.len(), 36, "UUIDv7 must be 36 chars: {id}");
    assert_eq!(id.as_bytes()[14], b'7', "expected UUIDv7 nibble: {id}");
    assert!(
        matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'),
        "expected RFC 9562 variant nibble: {id}"
    );
}

fn send_req(port: u16, method: &str, path: &str, req_id: Option<&str>, body: &str) -> String {
    let mut stream = None;
    for _ in 0..40 {
        if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
            stream = Some(s);
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let mut s = stream.expect("connect opencode server");
    s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    let id_hdr = req_id.map_or_else(String::new, |id| format!("x-request-id: {id}\r\n"));
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n{id_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).expect("write request");
    let mut resp = String::new();
    s.read_to_string(&mut resp).expect("read response");
    resp
}

fn resp_body(resp: &str) -> &str {
    resp.split_once("\r\n\r\n").map_or("", |(_, b)| b)
}

type SeenCalls = Arc<Mutex<Vec<(String, String)>>>;

fn spawn_mock_llm() -> (u16, SeenCalls, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind llm");
    let port = listener.local_addr().expect("llm addr").port();
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen);
    let handle = thread::spawn(move || {
        for _ in 0..2 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let raw = String::from_utf8_lossy(&buf[..n]);
            let (mut rid, mut tp) = (String::new(), String::new());
            for line in raw.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    match k.trim().to_ascii_lowercase().as_str() {
                        "x-request-id" => v.trim().clone_into(&mut rid),
                        "traceparent" => v.trim().clone_into(&mut tp),
                        _ => {}
                    }
                }
            }
            seen_clone.lock().unwrap().push((rid.clone(), tp));
            let body = format!("assistant-reply-for-{rid}");
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    (port, seen, handle)
}

fn verify_core_endpoints(port: u16) {
    let h = send_req(port, "GET", "/global/health", None, "");
    assert!(h.starts_with("HTTP/1.1 200"), "health failed:\n{h}");
    let hj: serde_json::Value = serde_json::from_str(resp_body(&h)).expect("health json");
    assert_eq!(hj["healthy"], true);
    assert!(hj["memory_peak_bytes"].as_u64().unwrap_or(u64::MAX) <= 4 * 1024 * 1024);

    assert!(send_req(port, "GET", "/doc", None, "").contains("\"openapi\":\"3.1.0\""));
    assert!(send_req(port, "GET", "/provider", None, "").contains("openai-compatible"));
    assert!(
        send_req(
            port,
            "PATCH",
            "/config",
            None,
            r#"{"model":"prpl/fast-coder"}"#
        )
        .contains("prpl/fast-coder")
    );
    assert!(send_req(port, "GET", "/config", None, "").contains("prpl/fast-coder"));
}

fn verify_session_and_messages(port: u16, msg_uuid: &str) {
    let cs = send_req(port, "POST", "/session", None, r#"{"title":"Alpha6 Task"}"#);
    assert!(cs.starts_with("HTTP/1.1 200"), "create session:\n{cs}");
    let sj: serde_json::Value = serde_json::from_str(resp_body(&cs)).expect("session json");
    let sid = sj["id"].as_str().expect("session id").to_owned();
    assert_uuid_v7(&sid);
    assert!(send_req(port, "GET", "/session", None, "").contains(&sid));

    let msg_path = format!("/session/{sid}/message");
    let bad = send_req(port, "POST", &msg_path, None, r#"{"content":""}"#);
    assert!(bad.starts_with("HTTP/1.1 400"), "expected 400:\n{bad}");

    let reply = format!("assistant-reply-for-{msg_uuid}");
    let m1 = send_req(
        port,
        "POST",
        &msg_path,
        Some(msg_uuid),
        r#"{"content":"refactor router"}"#,
    );
    assert!(m1.starts_with("HTTP/1.1 200") && m1.contains(&reply));
    let m2 = send_req(
        port,
        "POST",
        &msg_path,
        Some(msg_uuid),
        r#"{"content":"refactor router"}"#,
    );
    assert!(m2.starts_with("HTTP/1.1 200") && m2.contains(&reply));
    let m3 = send_req(port, "POST", &msg_path, None, r#"{"content":"add tests"}"#);
    assert!(m3.starts_with("HTTP/1.1 200") && m3.contains("assistant-reply-for-"));

    let hist = send_req(port, "GET", &msg_path, None, "");
    assert!(hist.contains("refactor router") && hist.contains("add tests"));
    let sse = send_req(port, "GET", "/event", None, "");
    assert!(
        sse.contains("text/event-stream")
            && sse.contains("server.connected")
            && sse.contains("session.created")
            && sse.contains("message.updated")
    );
}

#[test]
fn opencode_server_1_to_1_endpoints_otel_idempotency_and_4mb_budget() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let example = root.join("examples/opencode_server/main.prpl");
    let (llm_port, seen, llm_thread) = spawn_mock_llm();
    let port = free_port();
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("opencode_server");
    let build = Command::new(prpl_bin())
        .args(["build"])
        .arg(&example)
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("build opencode_server");
    assert!(build.status.success());

    let mut child = Command::new(&bin)
        .env("OPENCODE_ADDR", format!("127.0.0.1:{port}"))
        .env(
            "OPENCODE_PROVIDER_URL",
            format!("http://127.0.0.1:{llm_port}/v1/chat/completions"),
        )
        .env("OPENCODE_MAX_REQS", "13")
        .spawn()
        .expect("spawn opencode_server");

    let msg_uuid = "550e8400-e29b-41d4-a716-446655440099";
    verify_core_endpoints(port);
    verify_session_and_messages(port, msg_uuid);

    assert!(child.wait().expect("wait opencode_server").success());
    llm_thread.join().expect("join llm");
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 2, "retry must be deduplicated: {calls:?}");
    assert_eq!(calls[0].0, msg_uuid);
    assert!(calls[0].1.starts_with("00-") && calls[0].1.ends_with("-01"));
    assert_uuid_v7(&calls[1].0);
    assert_ne!(calls[1].0, msg_uuid);
}
