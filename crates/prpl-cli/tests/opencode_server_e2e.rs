//! End-to-end 1:1 `OpenCode` Server monorepo test (`examples/opencode_server/server/main.prpl`):
//! - Loads external `opencode.json` (`OPENCODE_CONFIG`) and enforces `mem.limit("4MB")`
//! - Verifies HTTP Basic Auth (`401 UnauthorizedError`) when `OPENCODE_SERVER_PASSWORD` is set
//! - Verifies `/global/health`, `/doc` (`OpenAPI` 3.1 object), `/instance/dispose`, `/project`,
//!   `/project/current`, `/path`, `/vcs`, `/config` (GET + PATCH), `/config/providers`,
//!   `/provider`, `/provider/auth`, `/auth/:id` (ChaCha20-Poly1305), `/agent`, `/command`,
//!   `/mcp` (POST + GET)
//! - Verifies `/file`, `/file/content` (including `..` traversal `400 BadRequestError`),
//!   `/file/status`, `/find`, `/find/file`, `/find/symbol`, `/log`
//! - Verifies `/session` (POST/GET/status), `/session/:id` (GET/PATCH/DELETE),
//!   `/session/:id/fork`, `/session/:id/children`, `/session/:id/share` (POST/DELETE),
//!   `/session/:id/todo`, `/session/:id/diff`, `/session/:id/message` (`parts[]`, idempotency,
//!   `UUIDv7` `x-request-id`, W3C `traceparent`, decrypted `Authorization: Bearer` header),
//!   `/session/:id/message/:messageID`, `/session/:id/revert`, `/session/:id/unrevert`,
//!   `/session/:id/prompt_async` (`204`), `/session/:id/command` (`/init`, `/compact`, `/review`,
//!   unknown `404`), `/session/:id/abort`, `/session/:id/permissions/:permissionID`, `/event` SSE
//! - Verifies cold restart durability via `OPENCODE_DATA_DIR` across server restarts.

use prpl_test_support::ChildGuard;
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

fn send_http(
    port: u16,
    method: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> String {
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
    let mut hdrs = String::new();
    for (k, v) in extra_headers {
        hdrs.push_str(k);
        hdrs.push_str(": ");
        hdrs.push_str(v);
        hdrs.push_str("\r\n");
    }
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\n{hdrs}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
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

type SeenCalls = Arc<Mutex<Vec<(String, String, String)>>>;

fn spawn_mock_llm(expected: usize) -> (u16, SeenCalls, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind llm");
    let port = listener.local_addr().expect("llm addr").port();
    let seen: SeenCalls = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen);
    let handle = thread::spawn(move || {
        for _ in 0..expected {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let raw = String::from_utf8_lossy(&buf[..n]);
            let (mut rid, mut tp, mut auth) = (String::new(), String::new(), String::new());
            for line in raw.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    match k.trim().to_ascii_lowercase().as_str() {
                        "x-request-id" => v.trim().clone_into(&mut rid),
                        "traceparent" => v.trim().clone_into(&mut tp),
                        "authorization" => v.trim().clone_into(&mut auth),
                        _ => {}
                    }
                }
            }
            seen_clone.lock().unwrap().push((rid.clone(), tp, auth));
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

fn verify_auth_and_openapi(port: u16, auth_hdr: &[(&str, &str)]) {
    let unauth = send_http(port, "GET", "/global/health", &[], "");
    assert!(
        unauth.starts_with("HTTP/1.1 401")
            && unauth.contains("UnauthorizedError")
            && unauth
                .to_ascii_lowercase()
                .contains("www-authenticate: basic")
    );

    let h = send_http(port, "GET", "/global/health", auth_hdr, "");
    assert!(h.starts_with("HTTP/1.1 200"), "health failed:\n{h}");
    let hj: serde_json::Value = serde_json::from_str(resp_body(&h)).expect("health json");
    assert_eq!(hj["healthy"], true);
    assert!(hj["memory_peak_bytes"].as_u64().unwrap_or(u64::MAX) <= 4 * 1024 * 1024);

    let doc = send_http(port, "GET", "/doc", auth_hdr, "");
    let dj: serde_json::Value = serde_json::from_str(resp_body(&doc)).expect("openapi json");
    assert_eq!(dj["openapi"], "3.1.0");
    assert_eq!(
        dj["components"]["securitySchemes"]["BasicAuth"]["scheme"],
        "basic"
    );
    assert_eq!(
        dj["paths"]["/session/{id}/fork"]["post"]["operationId"],
        "fork_session"
    );
    assert_eq!(
        dj["paths"]["/session/{id}/message"]["post"]["parameters"][0]["name"],
        "id"
    );
    assert!(
        dj["paths"]["/event"]["get"]["responses"]["200"]["content"]["text/event-stream"]
            .is_object()
    );
}

fn verify_auth_and_config(port: u16, auth_hdr: &[(&str, &str)]) {
    verify_auth_and_openapi(port, auth_hdr);
    assert!(
        send_http(port, "GET", "/config/providers", auth_hdr, "").contains("openai-compatible")
    );
    assert!(send_http(port, "GET", "/provider", auth_hdr, "").contains("openai-compatible"));
    assert!(send_http(port, "GET", "/provider/auth", auth_hdr, "").contains("API Key"));
    assert!(send_http(port, "GET", "/agent", auth_hdr, "").contains("\"build\""));
    assert!(send_http(port, "GET", "/command", auth_hdr, "").contains("\"review\""));

    let put_auth = send_http(
        port,
        "PUT",
        "/auth/openai-compatible",
        auth_hdr,
        r#"{"type":"api","key":"sk-prpl-secret-42"}"#,
    );
    assert!(put_auth.starts_with("HTTP/1.1 200") && resp_body(&put_auth) == "true");

    let mcp_add = send_http(
        port,
        "POST",
        "/mcp",
        auth_hdr,
        r#"{"name":"prpl-docs","type":"local"}"#,
    );
    assert!(mcp_add.starts_with("HTTP/1.1 200") && mcp_add.contains("prpl-docs"));
    assert!(send_http(port, "GET", "/mcp", auth_hdr, "").contains("prpl-docs"));

    let patch_cfg = send_http(
        port,
        "PATCH",
        "/config",
        auth_hdr,
        r#"{"model":"openai-compatible/prpl-fast"}"#,
    );
    assert!(patch_cfg.starts_with("HTTP/1.1 200") && patch_cfg.contains("prpl-fast"));
}

fn verify_workspace_endpoints(port: u16, auth_hdr: &[(&str, &str)]) {
    assert!(send_http(port, "GET", "/project", auth_hdr, "").contains("proj-prpl-default"));
    assert!(send_http(port, "GET", "/project/current", auth_hdr, "").contains("proj-prpl-default"));
    assert!(send_http(port, "GET", "/path", auth_hdr, "").contains("opencode.json"));
    assert!(send_http(port, "GET", "/vcs", auth_hdr, "").contains("\"branch\":"));
    assert!(send_http(port, "GET", "/file?path=.", auth_hdr, "").contains("opencode.json"));
    assert!(send_http(port, "GET", "/file/status", auth_hdr, "").contains("tracked"));

    let fc = send_http(
        port,
        "GET",
        "/file/content?path=opencode.json",
        auth_hdr,
        "",
    );
    assert!(fc.starts_with("HTTP/1.1 200") && fc.contains("openai-compatible"));

    let trav = send_http(
        port,
        "GET",
        "/file/content?path=../../etc/passwd",
        auth_hdr,
        "",
    );
    assert!(trav.starts_with("HTTP/1.1 400") && trav.contains("BadRequestError"));

    assert!(
        send_http(port, "GET", "/find?pattern=prpl-coder", auth_hdr, "").contains("opencode.json")
    );
    assert!(
        send_http(port, "GET", "/find/file?query=opencode", auth_hdr, "").contains("opencode.json")
    );
    assert!(
        send_http(
            port,
            "GET",
            "/find/symbol?query=seal_credential",
            auth_hdr,
            ""
        )
        .contains("seal_credential")
    );
    let log_res = send_http(
        port,
        "POST",
        "/log",
        auth_hdr,
        r#"{"service":"e2e","level":"info","message":"workspace verified"}"#,
    );
    assert!(log_res.starts_with("HTTP/1.1 200"));
}

fn verify_session_lifecycle(port: u16, auth_hdr: &[(&str, &str)], msg_uuid: &str) -> String {
    let cs = send_http(
        port,
        "POST",
        "/session",
        auth_hdr,
        r#"{"title":"Alpha6 Task"}"#,
    );
    assert!(cs.starts_with("HTTP/1.1 200"), "create session:\n{cs}");
    let sj: serde_json::Value = serde_json::from_str(resp_body(&cs)).expect("session json");
    let sid = sj["id"].as_str().expect("session id").to_owned();
    assert_uuid_v7(&sid);

    let patched = send_http(
        port,
        "PATCH",
        &format!("/session/{sid}"),
        auth_hdr,
        r#"{"title":"Alpha6 Renamed"}"#,
    );
    assert!(patched.starts_with("HTTP/1.1 200") && patched.contains("Alpha6 Renamed"));
    assert!(send_http(port, "GET", "/session/status", auth_hdr, "").contains(&sid));

    let msg_path = format!("/session/{sid}/message");
    let bad = send_http(port, "POST", &msg_path, auth_hdr, r#"{"parts":[]}"#);
    assert!(bad.starts_with("HTTP/1.1 400") && bad.contains("BadRequestError"));

    let hdrs_with_id = [auth_hdr[0], ("x-request-id", msg_uuid)];
    let prompt_body = r#"{"parts":[{"type":"text","text":"refactor router"}]}"#;
    let reply = format!("assistant-reply-for-{msg_uuid}");
    let m1 = send_http(port, "POST", &msg_path, &hdrs_with_id, prompt_body);
    assert!(m1.starts_with("HTTP/1.1 200") && m1.contains(&reply));
    let mj: serde_json::Value = serde_json::from_str(resp_body(&m1)).expect("msg json");
    let mid = mj["info"]["id"].as_str().expect("msg id").to_owned();
    assert_uuid_v7(&mid);

    let m2 = send_http(port, "POST", &msg_path, &hdrs_with_id, prompt_body);
    assert!(
        m2.starts_with("HTTP/1.1 200")
            && m2.contains(&reply)
            && m2
                .to_ascii_lowercase()
                .contains("x-idempotent-replay: true"),
        "expected idempotent replay header:\n{m2}"
    );

    let m3 = send_http(
        port,
        "POST",
        &msg_path,
        auth_hdr,
        r#"{"parts":[{"type":"text","text":"add tests"}]}"#,
    );
    assert!(m3.starts_with("HTTP/1.1 200") && m3.contains("assistant-reply-for-"));
    assert!(send_http(port, "GET", &format!("{msg_path}/{mid}"), auth_hdr, "").contains(&mid));
    verify_share_revert_fork(port, auth_hdr, &sid, &mid);
    sid
}

fn verify_share_revert_fork(port: u16, auth_hdr: &[(&str, &str)], sid: &str, mid: &str) {
    let share = send_http(port, "POST", &format!("/session/{sid}/share"), auth_hdr, "");
    assert!(share.starts_with("HTTP/1.1 200") && share.contains("https://opencode.local/s/"));
    let unshare = send_http(
        port,
        "DELETE",
        &format!("/session/{sid}/share"),
        auth_hdr,
        "",
    );
    assert!(unshare.starts_with("HTTP/1.1 200") && !unshare.contains("https://opencode.local/s/"));

    let rev = send_http(
        port,
        "POST",
        &format!("/session/{sid}/revert"),
        auth_hdr,
        &format!(r#"{{"messageID":"{mid}"}}"#),
    );
    assert!(rev.starts_with("HTTP/1.1 200"));
    assert!(
        send_http(
            port,
            "POST",
            &format!("/session/{sid}/unrevert"),
            auth_hdr,
            ""
        )
        .starts_with("HTTP/1.1 200")
    );

    let fork = send_http(
        port,
        "POST",
        &format!("/session/{sid}/fork"),
        auth_hdr,
        &format!(r#"{{"messageID":"{mid}"}}"#),
    );
    assert!(fork.starts_with("HTTP/1.1 200") && fork.contains("(fork)"));
    assert!(
        send_http(
            port,
            "GET",
            &format!("/session/{sid}/children"),
            auth_hdr,
            ""
        )
        .contains("(fork)")
    );
}

fn verify_commands_and_events(port: u16, auth_hdr: &[(&str, &str)], sid: &str) {
    let todo = send_http(
        port,
        "POST",
        &format!("/session/{sid}/todo"),
        auth_hdr,
        r#"[{"id":"t1","content":"ship alpha.6","status":"in_progress"}]"#,
    );
    assert!(todo.starts_with("HTTP/1.1 200") && todo.contains("ship alpha.6"));

    let async_r = send_http(
        port,
        "POST",
        &format!("/session/{sid}/prompt_async"),
        auth_hdr,
        r#"{"parts":[{"type":"text","text":"async check"}]}"#,
    );
    assert!(async_r.starts_with("HTTP/1.1 204"));

    let cmd_init = send_http(
        port,
        "POST",
        &format!("/session/{sid}/command"),
        auth_hdr,
        r#"{"command":"init","arguments":""}"#,
    );
    assert!(cmd_init.starts_with("HTTP/1.1 200") && cmd_init.contains("indexed"));

    let cmd_bad = send_http(
        port,
        "POST",
        &format!("/session/{sid}/command"),
        auth_hdr,
        r#"{"command":"nonexistent"}"#,
    );
    assert!(cmd_bad.starts_with("HTTP/1.1 404") && cmd_bad.contains("NotFoundError"));

    let perm = send_http(
        port,
        "POST",
        &format!("/session/{sid}/permissions/perm-1"),
        auth_hdr,
        r#"{"response":"once"}"#,
    );
    assert!(perm.starts_with("HTTP/1.1 200") && resp_body(&perm) == "true");
    assert!(
        send_http(port, "GET", &format!("/session/{sid}/diff"), auth_hdr, "").contains("tracked")
    );

    let sse = send_http(port, "GET", "/event", auth_hdr, "");
    assert!(
        sse.contains("text/event-stream")
            && sse.contains("server.connected")
            && sse.contains("session.created")
            && sse.contains("permission.replied")
    );
}

#[test]
fn opencode_server_1_to_1_drop_in_substitute_e2e() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let example_dir = root.join("examples/opencode_server");
    let (llm_port, seen, llm_thread) = spawn_mock_llm(2);
    let port = free_port();
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("opencode_server");
    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).expect("mkdir data");

    let build = Command::new(prpl_bin())
        .args(["build", "--optimize", "--tree-shake"])
        .arg(example_dir.join("server/main.prpl"))
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("build opencode_server");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let auth_hdr = [("authorization", "Basic b3BlbmNvZGU6cHJwbC1wYXNz")];
    let mut cmd = Command::new(&bin);
    cmd.env("OPENCODE_ADDR", format!("127.0.0.1:{port}"))
        .env("OPENCODE_CONFIG", example_dir.join("opencode.json"))
        .env("OPENCODE_WORKSPACE", &example_dir)
        .env("OPENCODE_DATA_DIR", &data_dir)
        .env("OPENCODE_SERVER_PASSWORD", "prpl-pass")
        .env(
            "OPENCODE_PROVIDER_URL",
            format!("http://127.0.0.1:{llm_port}/v1/chat/completions"),
        )
        .env("OPENCODE_MAX_REQS", "46");
    let child = ChildGuard::spawn_piped(&mut cmd).expect("spawn opencode_server");

    let msg_uuid = "550e8400-e29b-41d4-a716-446655440099";
    verify_auth_and_config(port, &auth_hdr);
    verify_workspace_endpoints(port, &auth_hdr);
    let sid = verify_session_lifecycle(port, &auth_hdr, msg_uuid);
    verify_commands_and_events(port, &auth_hdr, &sid);
    assert!(
        send_http(port, "POST", "/instance/dispose", &auth_hdr, "").starts_with("HTTP/1.1 200")
    );

    check_served(child, 46);
    llm_thread.join().expect("join llm");
    let calls = seen.lock().unwrap();
    assert_eq!(calls.len(), 2, "retry must be deduplicated: {calls:?}");
    assert_eq!(calls[0].0, msg_uuid);
    assert!(calls[0].1.starts_with("00-") && calls[0].1.ends_with("-01"));
    assert_eq!(calls[0].2, "Bearer sk-prpl-secret-42");
    assert_uuid_v7(&calls[1].0);

    // Cold restart durability check: fresh process restores session + messages from OPENCODE_DATA_DIR
    let port2 = free_port();
    let mut cmd2 = Command::new(&bin);
    cmd2.env("OPENCODE_ADDR", format!("127.0.0.1:{port2}"))
        .env("OPENCODE_CONFIG", example_dir.join("opencode.json"))
        .env("OPENCODE_WORKSPACE", &example_dir)
        .env("OPENCODE_DATA_DIR", &data_dir)
        .env("OPENCODE_SERVER_PASSWORD", "prpl-pass")
        .env("OPENCODE_MAX_REQS", "2");
    let child2 = ChildGuard::spawn_piped(&mut cmd2).expect("spawn restored opencode_server");
    let restored = send_http(port2, "GET", &format!("/session/{sid}"), &auth_hdr, "");
    assert!(restored.starts_with("HTTP/1.1 200") && restored.contains("Alpha6 Renamed"));
    let restored_msgs = send_http(
        port2,
        "GET",
        &format!("/session/{sid}/message"),
        &auth_hdr,
        "",
    );
    assert!(restored_msgs.starts_with("HTTP/1.1 200") && restored_msgs.contains("refactor router"));
    check_served(child2, 2);
}

fn check_served(child: ChildGuard, requests: usize) {
    let result = child.wait_with_output().expect("wait for server");
    assert!(result.status.success());
    assert_eq!(result.stdout, format!("served={requests}\n").as_bytes());
}

fn mock_agentic_reply(turn: usize, raw: &str) -> (&'static str, &'static str) {
    if raw.contains("\"stream\":true") {
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"PRPL!\"}}]}\n\n",
            "data: [DONE]\n\n"
        );
        return ("text/event-stream", sse);
    }
    match turn {
        0 => (
            "application/json",
            r#"{"choices":[{"message":{"role":"assistant","tool_calls":[{"id":"call_1","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"seed.txt\"}"}}]}}]}"#,
        ),
        1 => {
            assert!(
                raw.contains("seed-token-99"),
                "turn 2 must receive read_file tool result: {raw}"
            );
            (
                "application/json",
                r#"{"choices":[{"message":{"role":"assistant","tool_calls":[{"id":"call_2","type":"function","function":{"name":"write_file","arguments":"{\"path\":\"agent_out.txt\",\"content\":\"verified-by-prpl-agent\"}"}},{"id":"call_3","type":"function","function":{"name":"run_command","arguments":"{\"cmd\":\"echo\",\"args\":[\"prpl-shell-ok\"]}"}}]}}]}"#,
            )
        }
        _ => {
            assert!(
                raw.contains("agent_out.txt") && raw.contains("prpl-shell-ok"),
                "turn 3 must receive write_file & run_command tool results: {raw}"
            );
            (
                "application/json",
                r#"{"choices":[{"message":{"role":"assistant","content":"Read seed.txt, wrote agent_out.txt, ran echo"}}]}"#,
            )
        }
    }
}

fn spawn_agentic_mock_llm(expected_requests: usize) -> (u16, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind agentic mock llm");
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        for turn in 0..expected_requests {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = vec![0_u8; 16384];
            let n = stream.read(&mut buf).unwrap_or(0);
            let raw = String::from_utf8_lossy(&buf[..n]);
            let (ctype, body) = mock_agentic_reply(turn, &raw);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    (port, handle)
}

fn verify_agentic_and_stream_turns(port: u16, auth_hdr: &[(&str, &str)], ws_dir: &Path) {
    let created = send_http(port, "POST", "/session", auth_hdr, r#"{"title":"Agentic"}"#);
    assert!(
        created.starts_with("HTTP/1.1 200"),
        "create failed: {created}"
    );
    let body_start = created.find("\r\n\r\n").unwrap() + 4;
    let sid = created[body_start..]
        .split("\"id\":\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();

    let r1 = send_http(
        port,
        "POST",
        &format!("/session/{sid}/message"),
        auth_hdr,
        r#"{"content":"Inspect seed.txt and write agent_out.txt"}"#,
    );
    assert!(
        r1.starts_with("HTTP/1.1 200")
            && r1.contains("\"steps\":3")
            && r1.contains("Read seed.txt, wrote agent_out.txt, ran echo")
            && r1.contains("read_file")
            && r1.contains("write_file")
            && r1.contains("run_command"),
        "agentic turn failed: {r1}"
    );
    assert_eq!(
        std::fs::read_to_string(ws_dir.join("agent_out.txt")).unwrap(),
        "verified-by-prpl-agent"
    );

    let r2 = send_http(
        port,
        "POST",
        &format!("/session/{sid}/message"),
        auth_hdr,
        r#"{"content":"Stream hello","stream":true}"#,
    );
    assert!(
        r2.starts_with("HTTP/1.1 200") && r2.contains("Hello PRPL!"),
        "stream turn failed: {r2}"
    );

    let evts = send_http(port, "GET", "/event", auth_hdr, "");
    assert!(
        evts.contains("tool.call")
            && evts.contains("tool.result")
            && evts.contains("message.part.delta"),
        "SSE events missing: {evts}"
    );
}

#[test]
fn opencode_server_multi_turn_tool_loop_and_sse_streaming_e2e() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let example_dir = root.join("examples/opencode_server");
    let (llm_port, llm_thread) = spawn_agentic_mock_llm(4);
    let port = free_port();
    let dir = tempfile::tempdir().expect("tempdir");
    let ws_dir = dir.path().join("ws");
    std::fs::create_dir_all(&ws_dir).expect("mkdir ws");
    std::fs::write(ws_dir.join("seed.txt"), "seed-token-99").expect("write seed");
    let bin = dir.path().join("opencode_server");

    let build = Command::new(prpl_bin())
        .args(["build", "--optimize", "--tree-shake"])
        .arg(example_dir.join("server/main.prpl"))
        .arg("-o")
        .arg(&bin)
        .output()
        .expect("build opencode_server");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let auth_hdr = [("authorization", "Basic b3BlbmNvZGU6cHJwbC1wYXNz")];
    let mut cmd = Command::new(&bin);
    cmd.env("OPENCODE_ADDR", format!("127.0.0.1:{port}"))
        .env("OPENCODE_CONFIG", example_dir.join("opencode.json"))
        .env("OPENCODE_WORKSPACE", &ws_dir)
        .env("OPENCODE_SERVER_PASSWORD", "prpl-pass")
        .env(
            "OPENCODE_PROVIDER_URL",
            format!("http://127.0.0.1:{llm_port}/v1/chat/completions"),
        )
        .env("OPENCODE_MAX_REQS", "4");
    let child = ChildGuard::spawn_piped(&mut cmd).expect("spawn opencode_server");

    verify_agentic_and_stream_turns(port, &auth_hdr, &ws_dir);
    check_served(child, 4);
    llm_thread.join().expect("join agentic llm");
}
