//! End-to-end Debug Adapter Protocol (DAP) integration tests for `prpl-lsp`.

use prpl_lsp::dap::{read_dap_frame, serve_dap, write_dap_frame};
use serde_json::{Value, json};
use std::io::Cursor;
struct TempPrplFile(tempfile::TempPath);

impl TempPrplFile {
    fn new(prefix: &str, content: &str) -> Self {
        let path = tempfile::Builder::new()
            .prefix(prefix)
            .suffix(".prpl")
            .tempfile()
            .unwrap()
            .into_temp_path();
        std::fs::write(&path, content).expect("write temporary .prpl file");
        Self(path)
    }

    fn path_str(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

fn run_dap_session(requests: &[Value]) -> Vec<Value> {
    let mut input = Vec::new();
    for req in requests {
        write_dap_frame(&mut input, req).expect("encode DAP request frame");
    }
    let mut output = Vec::new();
    serve_dap(Cursor::new(input), &mut output).expect("serve_dap should succeed");

    let mut reader = Cursor::new(output);
    let mut messages = Vec::new();
    while let Some(msg) = read_dap_frame(&mut reader).expect("decode DAP output frame") {
        messages.push(msg);
    }
    messages
}

fn find_response<'a>(msgs: &'a [Value], request_seq: u64, command: &str) -> &'a Value {
    msgs.iter()
        .find(|m| {
            m["type"] == "response" && m["request_seq"] == request_seq && m["command"] == command
        })
        .unwrap_or_else(|| panic!("missing response for seq={request_seq} command={command}"))
}

#[test]
fn dap_full_handshake_breakpoints_inspection_step_output_and_disconnect() {
    let script = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-lsp/dap_e2e_dap_full_handshake_breakpoints_inspection_step_o.prpl"
    ));
    let file = TempPrplFile::new("full", script);
    let prog = file.path_str();

    let requests = vec![
        json!({ "seq": 1, "type": "request", "command": "initialize", "arguments": { "adapterID": "prpl" } }),
        json!({ "seq": 2, "type": "request", "command": "launch", "arguments": { "program": prog } }),
        json!({
            "seq": 3, "type": "request", "command": "setBreakpoints",
            "arguments": {
                "source": { "path": prog },
                "breakpoints": [{ "line": 2 }, { "line": 5 }]
            }
        }),
        json!({ "seq": 4, "type": "request", "command": "configurationDone" }),
        json!({ "seq": 5, "type": "request", "command": "threads" }),
        json!({ "seq": 6, "type": "request", "command": "stackTrace", "arguments": { "threadId": 1 } }),
        json!({ "seq": 7, "type": "request", "command": "scopes", "arguments": { "frameId": 1 } }),
        json!({ "seq": 8, "type": "request", "command": "variables", "arguments": { "variablesReference": 1 } }),
        json!({ "seq": 9, "type": "request", "command": "evaluate", "arguments": { "expression": "total" } }),
        json!({ "seq": 10, "type": "request", "command": "evaluate", "arguments": { "expression": "cfg.mode" } }),
        json!({ "seq": 11, "type": "request", "command": "evaluate", "arguments": { "expression": "alpha * 2 + beta" } }),
        json!({ "seq": 12, "type": "request", "command": "next", "arguments": { "threadId": 1 } }),
        json!({ "seq": 13, "type": "request", "command": "stackTrace", "arguments": { "threadId": 1 } }),
        json!({ "seq": 14, "type": "request", "command": "continue", "arguments": { "threadId": 1 } }),
        json!({ "seq": 15, "type": "request", "command": "stackTrace", "arguments": { "threadId": 1 } }),
        json!({ "seq": 16, "type": "request", "command": "continue", "arguments": { "threadId": 1 } }),
        json!({ "seq": 17, "type": "request", "command": "disconnect" }),
    ];

    let msgs = run_dap_session(&requests);
    assert_initialize(&msgs);
    assert_breakpoints_and_stops(&msgs);
    assert_stack_and_variables(&msgs, &prog);
    assert_evaluations(&msgs);
    assert_stepping_and_output(&msgs);
}

fn assert_initialize(msgs: &[Value]) {
    let init = find_response(msgs, 1, "initialize");
    assert_eq!(init["success"], true);
    assert_eq!(
        init["body"],
        json!({
            "supportsConfigurationDoneRequest": true,
            "supportsEvaluateForHovers": true,
            "supportsFunctionBreakpoints": false,
            "supportsSingleThreadExecutionRequests": true,
        })
    );
    assert!(
        msgs.iter()
            .any(|m| m["type"] == "event" && m["event"] == "initialized")
    );
}

fn assert_breakpoints_and_stops(msgs: &[Value]) {
    assert_eq!(find_response(msgs, 2, "launch")["success"], true);
    let bps = find_response(msgs, 3, "setBreakpoints");
    assert_eq!(bps["success"], true);
    let bp_arr = bps["body"]["breakpoints"].as_array().unwrap();
    assert_eq!(bp_arr.len(), 2);
    assert_eq!(bp_arr[0]["verified"], true);
    assert_eq!(bp_arr[0]["line"], 2);

    assert_eq!(find_response(msgs, 4, "configurationDone")["success"], true);
    let reasons: Vec<&str> = msgs
        .iter()
        .filter(|m| m["type"] == "event" && m["event"] == "stopped")
        .filter_map(|m| m["body"]["reason"].as_str())
        .collect();
    assert_eq!(reasons, vec!["breakpoint", "step", "breakpoint"]);
}

fn assert_stack_and_variables(msgs: &[Value], prog: &str) {
    assert_eq!(
        find_response(msgs, 5, "threads")["body"]["threads"],
        json!([{ "id": 1, "name": "main" }])
    );

    let frame = &find_response(msgs, 6, "stackTrace")["body"]["stackFrames"][0];
    assert_eq!(frame["id"], 1);
    assert_eq!(frame["name"], "main");
    assert_eq!(frame["source"]["path"], prog);
    assert_eq!(frame["line"], 2);
    assert_eq!(frame["column"], 1);

    assert_eq!(
        find_response(msgs, 7, "scopes")["body"]["scopes"],
        json!([{ "name": "Globals", "variablesReference": 1, "expensive": false }])
    );

    let vars = find_response(msgs, 8, "variables")["body"]["variables"]
        .as_array()
        .unwrap();
    let names: Vec<&str> = vars.iter().filter_map(|v| v["name"].as_str()).collect();
    assert_eq!(names, vec!["alpha", "beta", "cfg", "total"]);
    assert_eq!(
        vars[0],
        json!({ "name": "alpha", "value": "10", "type": "int", "variablesReference": 0 })
    );
    assert_eq!(vars[3]["value"], "42");
}

fn assert_evaluations(msgs: &[Value]) {
    let eval_direct = find_response(msgs, 9, "evaluate");
    assert_eq!(eval_direct["success"], true);
    assert_eq!(
        eval_direct["body"],
        json!({ "result": "42", "type": "int", "variablesReference": 0 })
    );

    let eval_field = find_response(msgs, 10, "evaluate");
    assert_eq!(eval_field["success"], true);
    assert_eq!(
        eval_field["body"],
        json!({ "result": "debug", "type": "text", "variablesReference": 0 })
    );

    let eval_expr = find_response(msgs, 11, "evaluate");
    assert_eq!(eval_expr["success"], true);
    assert_eq!(
        eval_expr["body"],
        json!({ "result": "52", "type": "int", "variablesReference": 0 })
    );
}

fn assert_stepping_and_output(msgs: &[Value]) {
    assert_eq!(
        find_response(msgs, 13, "stackTrace")["body"]["stackFrames"][0]["line"],
        3
    );
    assert_eq!(
        find_response(msgs, 15, "stackTrace")["body"]["stackFrames"][0]["line"],
        5
    );

    let out_ev = msgs
        .iter()
        .find(|m| {
            m["type"] == "event" && m["event"] == "output" && m["body"]["category"] == "stdout"
        })
        .expect("expected stdout output event");
    assert_eq!(out_ev["body"]["output"], "sum=42\n");
    assert!(
        msgs.iter()
            .any(|m| m["type"] == "event" && m["event"] == "exited" && m["body"]["exitCode"] == 0)
    );
    assert!(
        msgs.iter()
            .any(|m| m["type"] == "event" && m["event"] == "terminated")
    );
    assert_eq!(find_response(msgs, 17, "disconnect")["success"], true);
}

#[test]
fn dap_entry_stop_with_fn_main_cli_args_and_terminate() {
    let script = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-lsp/dap_e2e_dap_entry_stop_with_fn_main_cli_args_and_termina.prpl"
    ));
    let file = TempPrplFile::new("main_args", script);
    let prog = file.path_str();

    let requests = vec![
        json!({ "seq": 1, "type": "request", "command": "initialize" }),
        json!({
            "seq": 2, "type": "request", "command": "launch",
            "arguments": { "program": prog, "args": ["world"] }
        }),
        json!({ "seq": 3, "type": "request", "command": "configurationDone" }),
        json!({ "seq": 4, "type": "request", "command": "stackTrace", "arguments": { "threadId": 1 } }),
        json!({ "seq": 5, "type": "request", "command": "stepIn", "arguments": { "threadId": 1 } }),
        json!({ "seq": 6, "type": "request", "command": "stackTrace", "arguments": { "threadId": 1 } }),
        json!({ "seq": 7, "type": "request", "command": "continue", "arguments": { "threadId": 1 } }),
        json!({ "seq": 8, "type": "request", "command": "terminate" }),
    ];

    let msgs = run_dap_session(&requests);

    let first_stop = msgs
        .iter()
        .find(|m| m["type"] == "event" && m["event"] == "stopped")
        .expect("expected initial stopped event");
    assert_eq!(first_stop["body"]["reason"], "entry");
    assert_eq!(
        find_response(&msgs, 4, "stackTrace")["body"]["stackFrames"][0]["line"],
        2
    );
    assert_eq!(
        find_response(&msgs, 6, "stackTrace")["body"]["stackFrames"][0]["line"],
        3
    );

    let out_ev = msgs
        .iter()
        .find(|m| {
            m["type"] == "event" && m["event"] == "output" && m["body"]["category"] == "stdout"
        })
        .expect("expected stdout output");
    assert_eq!(out_ev["body"]["output"], "hello world\n");
    assert_eq!(find_response(&msgs, 8, "terminate")["success"], true);
}

#[test]
fn dap_empty_program_and_error_handling() {
    let empty_file = TempPrplFile::new(
        "empty",
        "// declarations only\ntype Point = { x: int, y: int }\n",
    );
    let msgs = run_dap_session(&[
        json!({ "seq": 1, "type": "request", "command": "initialize" }),
        json!({ "seq": 2, "type": "request", "command": "launch", "arguments": { "program": empty_file.path_str() } }),
        json!({ "seq": 3, "type": "request", "command": "configurationDone" }),
        json!({ "seq": 4, "type": "request", "command": "evaluate", "arguments": { "expression": "missing_var" } }),
        json!({ "seq": 5, "type": "request", "command": "launch", "arguments": {} }),
        json!({ "seq": 6, "type": "request", "command": "unknownCmd" }),
        json!({ "seq": 7, "type": "request", "command": "disconnect" }),
    ]);

    assert_eq!(
        find_response(&msgs, 3, "configurationDone")["success"],
        true
    );
    assert!(
        !msgs
            .iter()
            .any(|m| m["type"] == "event" && m["event"] == "stopped")
    );
    assert!(
        msgs.iter()
            .any(|m| m["type"] == "event" && m["event"] == "terminated")
    );
    assert_eq!(find_response(&msgs, 4, "evaluate")["success"], false);
    assert_eq!(find_response(&msgs, 5, "launch")["success"], false);
    assert_eq!(find_response(&msgs, 6, "unknownCmd")["success"], false);
    assert_eq!(find_response(&msgs, 7, "disconnect")["success"], true);
}

#[test]
fn dap_rejects_oversized_content_length_without_oom() {
    let huge = b"Content-Length: 999999999999\r\n\r\n";
    let err = read_dap_frame(&mut Cursor::new(&huge[..]))
        .expect_err("oversized Content-Length must be rejected");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

    let mut out = Vec::new();
    let serve_err = serve_dap(Cursor::new(&huge[..]), &mut out)
        .expect_err("serve_dap must reject oversized Content-Length");
    assert_eq!(serve_err.kind(), std::io::ErrorKind::InvalidData);
    assert!(out.is_empty());

    let just_over_cap = format!("Content-Length: {}\r\n\r\n", 64 * 1024 * 1024 + 1);
    let cap_err = read_dap_frame(&mut Cursor::new(just_over_cap.as_bytes()))
        .expect_err("frame 1 byte over 64 MiB cap must be rejected");
    assert_eq!(cap_err.kind(), std::io::ErrorKind::InvalidData);
}
