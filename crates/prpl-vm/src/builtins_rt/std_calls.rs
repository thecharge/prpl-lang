//! `std/*` module calls (queues, MVCC boards, HTTP/DB/testing/probe/mem, bits, text, stats, JSON/CSV).

use super::read_process_rss_bytes;
use crate::eval::{
    Control, HttpMockEntry, Vm, VmConfig, as_i64, as_u64, extract_floats, run_program,
    validation_err,
};
use crate::value::{Value, VmFault, show_value};
use indexmap::IndexMap;
use prpl_stdlib::{MvccBoard, RingBuf, bits, html, json, stats, text};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

impl Vm<'_> {
    pub(super) fn eval_std_state_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(v) = self.eval_std_queue_call(module, func, args, line)? {
            return Ok(Some(v));
        }
        if let Some(v) = self.eval_std_board_call(module, func, args, line)? {
            return Ok(Some(v));
        }
        if let Some(v) = self.eval_std_log_call(module, func, args) {
            return Ok(Some(v));
        }
        self.eval_std_io_testing_call(module, func, args, line)
    }

    fn eval_std_log_call(&mut self, module: &str, func: &str, args: &[Value]) -> Option<Value> {
        if module != "log" {
            return None;
        }
        if func == "set_level" {
            let lvl = args.first().map_or_else(String::new, show_value);
            self.log_level = crate::eval::parse_log_level(&lvl);
            return Some(Value::Void);
        }
        if func == "child" {
            let out = match args.first() {
                Some(Value::Record(r)) => Value::Record(r.clone()),
                _ => Value::Record(IndexMap::new()),
            };
            return Some(out);
        }
        let level_num: u8 = match func {
            "debug" => 20,
            "info" => 30,
            "warn" => 40,
            "error" => 50,
            _ => return None,
        };
        if level_num < self.log_level {
            return Some(Value::Text(String::new()));
        }
        let msg = args.first().map_or_else(String::new, show_value);
        let mut obj = serde_json::Map::new();
        obj.insert("level".to_owned(), serde_json::json!(level_num));
        obj.insert(
            "time".to_owned(),
            serde_json::json!(super::monotonic_now_ns() / 1_000_000),
        );
        obj.insert("msg".to_owned(), serde_json::json!(msg));
        if !self.otel_trace_id.is_empty() {
            obj.insert("trace_id".to_owned(), serde_json::json!(self.otel_trace_id));
        }
        if let Some(span_id) = self.otel_stack.last() {
            obj.insert("span_id".to_owned(), serde_json::json!(span_id));
        }
        if let Some(Value::Record(fields)) = args.get(1) {
            for (k, v) in fields {
                if prpl_constants::is_secret_log_key(k) {
                    obj.insert(k.clone(), serde_json::json!("[REDACTED]"));
                } else {
                    obj.insert(k.clone(), vm_val_to_log_json(v));
                }
            }
        }
        let line = serde_json::Value::Object(obj).to_string();
        self.stdout.push_str(&line);
        self.stdout.push('\n');
        Some(Value::Text(line))
    }

    fn eval_std_queue_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match (module, func) {
            ("queue", "ring") => {
                let raw_cap = as_i64(args.first());
                if raw_cap <= 0 {
                    return Err(Control::Fault(VmFault::new(
                        "F005",
                        line,
                        "ring capacity must be positive",
                    )));
                }
                let cap = usize::try_from(raw_cap).unwrap_or(1);
                let id = self.rings.len();
                self.rings.push(RingBuf::new(cap));
                Ok(Some(Value::RingHandle(id)))
            }
            ("queue", "push") => {
                if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.rings.get_mut(*id)
                    && let Some(val) = args.get(1)
                {
                    let evicted = ring.push_returning_evicted(val.clone());
                    return Ok(Some(evicted.unwrap_or(Value::Null)));
                }
                Ok(Some(Value::Null))
            }
            ("queue", "pop") => {
                if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.rings.get_mut(*id)
                {
                    return Ok(Some(ring.pop().unwrap_or(Value::Null)));
                }
                Ok(Some(Value::Null))
            }
            ("queue", "items") => {
                if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.rings.get(*id)
                {
                    return Ok(Some(Value::List(ring.items())));
                }
                Ok(Some(Value::List(Vec::new())))
            }
            ("queue", "len") => {
                let n = if let Some(Value::RingHandle(id)) = args.first()
                    && let Some(ring) = self.rings.get(*id)
                {
                    ring.len()
                } else {
                    0
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            _ => Ok(None),
        }
    }

    fn eval_std_board_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match (module, func) {
            ("board", "open") => {
                let id = self.boards.len();
                self.boards.push(MvccBoard::open());
                Ok(Some(Value::BoardHandle(id)))
            }
            ("board", "set" | "put") => {
                if let Some(Value::BoardHandle(id)) = args.first()
                    && let Some(board) = self.boards.get_mut(*id)
                    && let Some(k) = args.get(1)
                    && let Some(v) = args.get(2)
                {
                    board.put(show_value(k), v.clone());
                }
                Ok(Some(Value::Void))
            }
            ("board", "get") => {
                if let Some(Value::BoardHandle(id)) = args.first()
                    && let Some(board) = self.boards.get(*id)
                    && let Some(k) = args.get(1)
                {
                    return Ok(Some(
                        board
                            .get_at(board.version(), &show_value(k))
                            .unwrap_or(Value::Null),
                    ));
                }
                Ok(Some(Value::Null))
            }
            ("board", "get_or_make") => {
                if let Some(Value::BoardHandle(id)) = args.first()
                    && let Some(k) = args.get(1)
                    && let Some(maker) = args.get(2)
                {
                    let key = show_value(k);
                    if let Some(board) = self.boards.get(*id)
                        && let Some(existing) = board.get_at(board.version(), &key)
                    {
                        return Ok(Some(existing));
                    }
                    let made = self.invoke_value(maker.clone(), Vec::new(), line)?;
                    if let Some(board) = self.boards.get_mut(*id) {
                        board.put(key, made.clone());
                    }
                    return Ok(Some(made));
                }
                Ok(Some(Value::Null))
            }
            ("board", "len") => {
                let n = match args.first() {
                    Some(Value::BoardHandle(id)) => self.boards.get(*id).map_or(0, MvccBoard::len),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            ("board", "keys") => {
                let keys = match args.first() {
                    Some(Value::BoardHandle(id)) => {
                        self.boards.get(*id).map_or_else(Vec::new, |b| {
                            b.keys().into_iter().map(Value::Text).collect()
                        })
                    }
                    _ => Vec::new(),
                };
                Ok(Some(Value::List(keys)))
            }
            ("board", "delete") => {
                let removed = match (args.first(), args.get(1)) {
                    (Some(Value::BoardHandle(id)), Some(k)) => self
                        .boards
                        .get_mut(*id)
                        .is_some_and(|b| b.delete(&show_value(k))),
                    _ => false,
                };
                Ok(Some(Value::Bool(removed)))
            }
            _ => Ok(None),
        }
    }

    fn eval_std_io_testing_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match (module, func) {
            ("http", "get") => self.eval_http_get(args, line).map(Some),
            ("http", "serve_fixed") => Ok(Some(Value::Err {
                kind: "HttpError".to_owned(),
                message: "http.serve_fixed requires native Linux".to_owned(),
                fields: BTreeMap::new(),
            })),
            ("http", "serve") => self.eval_http_serve(args, line).map(Some),
            ("testing", "mock") => {
                let url = show_value(args.first().unwrap_or(&Value::Void));
                let body = show_value(args.get(1).unwrap_or(&Value::Void));
                let status = args.get(2).map_or(200, |v| as_i64(Some(v)));
                self.http_mocks.insert(
                    url,
                    HttpMockEntry {
                        down: false,
                        status,
                        body,
                    },
                );
                Ok(Some(Value::Void))
            }
            ("testing", "mock_down") => {
                let url = show_value(args.first().unwrap_or(&Value::Void));
                self.http_mocks.insert(
                    url,
                    HttpMockEntry {
                        down: true,
                        status: 0,
                        body: String::new(),
                    },
                );
                Ok(Some(Value::Void))
            }
            ("testing", "tempdir") => self.eval_testing_tempdir(line).map(Some),
            ("testing", "snapshot") => self.eval_testing_snapshot(args, line).map(Some),
            ("testing", "run") => self.eval_testing_run(args, line).map(Some),
            ("db", "query_with" | "query") => {
                let mut row = IndexMap::new();
                if let Some(Value::List(params)) = args.get(1)
                    && let Some(first) = params.first()
                {
                    row.insert("id".to_owned(), first.clone());
                } else {
                    row.insert("id".to_owned(), Value::Int(1));
                }
                Ok(Some(Value::List(vec![Value::Record(row)])))
            }
            ("probe", "steps") => Ok(Some(Value::Int(
                i64::try_from(self.probe.steps).unwrap_or(i64::MAX),
            ))),
            ("probe", "bytes") => Ok(Some(Value::Int(
                i64::try_from(self.probe.bytes).unwrap_or(i64::MAX),
            ))),
            ("mem", "used") => Ok(Some(Value::Int(
                i64::try_from(self.live_bytes).unwrap_or(i64::MAX),
            ))),
            ("mem", "peak") => Ok(Some(Value::Int(
                i64::try_from(self.peak_bytes).unwrap_or(i64::MAX),
            ))),
            ("mem", "rss_bytes") => Ok(Some(Value::Int(read_process_rss_bytes(self.peak_bytes)))),
            ("meta", "version") => Ok(Some(Value::Text(prpl_stdlib::PRPL_VERSION.to_owned()))),
            ("meta", "author") => Ok(Some(Value::Text(prpl_stdlib::PRPL_AUTHOR.to_owned()))),
            ("meta", "about") => Ok(Some(Value::Text(prpl_stdlib::PRPL_ABOUT.to_owned()))),
            ("meta", "license") => Ok(Some(Value::Text(prpl_stdlib::PRPL_LICENSE.to_owned()))),
            ("meta", "git_rev") => Ok(Some(Value::Text("dev".to_owned()))),
            ("meta", "lock_sha256") => Ok(Some(Value::Text(
                "0000000000000000000000000000000000000000000000000000000000000000".to_owned(),
            ))),
            ("fs", _) => Ok(self.eval_std_fs(func, args)),
            ("regex", _) => Ok(self.eval_std_regex(func, args)),
            _ => Ok(None),
        }
    }

    fn eval_http_get(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        let url = show_value(args.first().unwrap_or(&Value::Void));
        if let Some(mock) = self.http_mocks.get(&url).cloned() {
            if mock.down {
                let mut fields = BTreeMap::new();
                fields.insert("url".to_owned(), Value::Text(url.clone()));
                return Ok(Value::Err {
                    kind: "HttpError".to_owned(),
                    message: format!("down: {url}"),
                    fields,
                });
            }
            let mut rec = IndexMap::new();
            rec.insert("status".to_owned(), Value::Int(mock.status));
            rec.insert("body".to_owned(), Value::Text(mock.body));
            rec.insert("url".to_owned(), Value::Text(url));
            return Ok(Value::Record(rec));
        }
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                format!(
                    "E043: the unit test \"{tname}\" uses the network (http.get {url}) without testing.mock. Mark it @integration or @e2e, or use testing.mock."
                ),
            )));
        }
        let mut rec = IndexMap::new();
        rec.insert("status".to_owned(), Value::Int(200));
        rec.insert("body".to_owned(), Value::Text("ok".to_owned()));
        rec.insert("url".to_owned(), Value::Text(url));
        Ok(Value::Record(rec))
    }

    fn eval_http_serve(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                format!(
                    "E043: the unit test \"{tname}\" opens a network server (http.serve). Mark it @integration or @e2e."
                ),
            )));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = args;
            return Ok(Value::Err {
                kind: "HttpError".to_owned(),
                message: "http.serve is unavailable in browser WASM".to_owned(),
                fields: BTreeMap::new(),
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::io::Write;
            use std::net::TcpListener;

            let addr = show_value(args.first().unwrap_or(&Value::Void));
            let Some(handler) = args.get(1).cloned() else {
                return Ok(Value::Err {
                    kind: "HttpError".to_owned(),
                    message: "http.serve requires (addr, handler)".to_owned(),
                    fields: BTreeMap::new(),
                });
            };
            let max_requests = args.get(2).map_or(0_i64, |v| as_i64(Some(v)));
            let listener = match TcpListener::bind(&addr) {
                Ok(l) => l,
                Err(e) => {
                    return Ok(Value::Err {
                        kind: "HttpError".to_owned(),
                        message: format!("bind {addr} failed: {e}"),
                        fields: BTreeMap::new(),
                    });
                }
            };
            let mut served: i64 = 0;
            while max_requests <= 0 || served < max_requests {
                let (mut stream, _) = match listener.accept() {
                    Ok(s) => s,
                    Err(e) => {
                        return Ok(Value::Err {
                            kind: "HttpError".to_owned(),
                            message: format!("accept failed: {e}"),
                            fields: BTreeMap::new(),
                        });
                    }
                };
                let Some(req) = parse_http_request(&stream) else {
                    continue;
                };
                let resp = self.invoke_value(handler.clone(), vec![req], line)?;
                let (status, content_type, resp_body) = extract_http_response(resp);
                let reason = http_status_reason(status);
                let head = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    resp_body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(resp_body.as_bytes());
                let _ = stream.flush();
                served += 1;
            }
            Ok(Value::Int(served))
        }
    }

    fn eval_testing_tempdir(&mut self, line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                format!(
                    "E043: the unit test \"{tname}\" uses a temp folder. Mark it @integration or @e2e, or use testing.mock."
                ),
            )));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let vdir = format!("/tmp/prpl-virtual-{}", self.temp_dirs.len());
            self.temp_dirs.push(std::path::PathBuf::from(&vdir));
            return Ok(Value::Text(vdir));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let uniq = format!(
                "prpl-test-{}-{}-{}",
                std::process::id(),
                self.temp_dirs.len(),
                self.probe.steps
            );
            let dir = std::env::temp_dir().join(uniq);
            let _ = fs::create_dir_all(&dir);
            self.temp_dirs.push(dir.clone());
            Ok(Value::Text(dir.display().to_string()))
        }
    }

    fn eval_testing_snapshot(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        self.snap_count += 1;
        let tname = self.cfg.test_name.as_deref().unwrap_or("test");
        let key = if let Some(label) = args.get(1) {
            format!("{tname} / {}", show_value(label))
        } else {
            format!("{tname} #{}", self.snap_count)
        };
        let got = match args.first() {
            Some(Value::Text(s)) => s.clone(),
            Some(other) => show_value(other),
            None => String::new(),
        };
        let snap_path = self.cfg.source_file.as_ref().map(|p| {
            let dir = p.parent().unwrap_or_else(|| Path::new("."));
            let base = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("test.prpl");
            dir.join("__snapshots__").join(format!("{base}.snap"))
        });
        let entries = snap_path
            .as_ref()
            .map(|p| {
                let key_str = p.to_string_lossy().replace('\\', "/");
                let norm_key = key_str.strip_prefix("./").unwrap_or(&key_str);
                if let Some(vraw) = self
                    .virtual_fs
                    .get(&key_str)
                    .or_else(|| self.virtual_fs.get(norm_key))
                {
                    parse_p0_snapshots(vraw)
                } else if cfg!(target_arch = "wasm32") {
                    BTreeMap::new()
                } else {
                    load_p0_snapshots(p)
                }
            })
            .unwrap_or_default();
        match entries.get(&key) {
            None => {
                if self.cfg.snapshot_ci {
                    return Err(Control::Fault(VmFault::new(
                        "F001",
                        line,
                        format!(
                            "the snapshot \"{key}\" is missing. Run prpl test without --ci to write it."
                        ),
                    )));
                }
                self.snapshot_writes.insert(key, got);
                Ok(Value::Void)
            }
            Some(want) if want == &got => Ok(Value::Void),
            Some(want) => {
                if self.cfg.snapshot_update {
                    self.snapshot_writes.insert(key, got);
                    return Ok(Value::Void);
                }
                let mut diff = String::new();
                for w in want.lines() {
                    diff.push('-');
                    diff.push_str(w);
                    diff.push('\n');
                }
                for g in got.lines() {
                    diff.push('+');
                    diff.push_str(g);
                    diff.push('\n');
                }
                Err(Control::Fault(VmFault::new(
                    "F001",
                    line,
                    format!(
                        "the snapshot \"{key}\" changed. Run prpl test --update if the change is right.\n{diff}"
                    ),
                )))
            }
        }
    }

    fn eval_testing_run(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.test_tier != "e2e" {
            let tname = self.cfg.test_name.as_deref().unwrap_or("test");
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                format!(
                    "E043: testing.run starts a program, so the test \"{tname}\" must be marked @e2e."
                ),
            )));
        }
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        let target = self.cfg.base_dir.join(&rel);
        let file_base = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&rel)
            .to_owned();
        let src = self.load_testing_run_source(&rel, &target, &file_base, line)?;
        let parsed = prpl_syntax::parse(&src, &target.display().to_string());
        if !parsed.diags.is_empty() {
            let mut rec = IndexMap::new();
            rec.insert("exit".to_owned(), Value::Int(3));
            rec.insert("stdout".to_owned(), Value::Text(String::new()));
            rec.insert(
                "stderr".to_owned(),
                Value::Text(format!("{}", parsed.diags[0])),
            );
            return Ok(Value::Record(rec));
        }
        let mut cli_args = Vec::new();
        let mut env_vars = self.cfg.env_vars.clone();
        if let Some(Value::Record(opts)) = args.get(1) {
            if let Some(Value::List(a)) = opts.get("args") {
                for item in a {
                    cli_args.push(show_value(item));
                }
            }
            if let Some(Value::Record(ev)) = opts.get("env") {
                for (k, v) in ev {
                    env_vars.insert(k.clone(), show_value(v));
                }
            }
        }
        let child_cfg = VmConfig {
            base_dir: target
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf(),
            cli_args,
            env_vars,
            source_file: Some(target),
            max_steps: self.cfg.max_steps,
            ..VmConfig::default()
        };
        let out = run_program(&parsed.program, &child_cfg);
        self.covered_lines.extend(out.covered_lines);
        let mut stderr = out.stderr;
        if let Some(msg) = out.exit_message {
            stderr.push_str(&msg);
            stderr.push('\n');
        } else if let Some(fault) = out.fault {
            use std::fmt::Write as _;
            let _ = writeln!(stderr, "{}: {}", fault.code, fault.message);
        }
        let mut rec = IndexMap::new();
        rec.insert("exit".to_owned(), Value::Int(i64::from(out.exit_code)));
        rec.insert("stdout".to_owned(), Value::Text(out.stdout));
        rec.insert("stderr".to_owned(), Value::Text(stderr));
        Ok(Value::Record(rec))
    }

    fn load_testing_run_source(
        &self,
        rel: &str,
        target: &Path,
        file_base: &str,
        line: usize,
    ) -> Result<String, Control> {
        if let Some(override_src) = self.cfg.mutated_files.get(file_base) {
            return Ok(override_src.clone());
        }
        if let Some(vsrc) = self
            .virtual_fs
            .get(rel)
            .or_else(|| self.virtual_fs.get(file_base))
        {
            return Ok(vsrc.clone());
        }
        fs::read_to_string(target)
            .map_err(|e| Control::Fault(VmFault::new("F007", line, format!("testing.run: {e}"))))
    }
}

pub(super) fn eval_std_pure_call(module: &str, func: &str, args: &[Value]) -> Option<Value> {
    match (module, func) {
        ("bits", "and") => Some(Value::Int(
            bits::and(as_u64(args.first()), as_u64(args.get(1))).cast_signed(),
        )),
        ("bits", "or") => Some(Value::Int(
            bits::or(as_u64(args.first()), as_u64(args.get(1))).cast_signed(),
        )),
        ("bits", "xor") => Some(Value::Int(
            bits::xor(as_u64(args.first()), as_u64(args.get(1))).cast_signed(),
        )),
        ("bits", "not") => Some(Value::Int((!as_u64(args.first())).cast_signed())),
        ("bits", "shl") => {
            let v = as_u64(args.first());
            let s = u32::try_from(as_u64(args.get(1)) & 63).unwrap_or(0);
            Some(Value::Int(v.wrapping_shl(s).cast_signed()))
        }
        ("bits", "shr") => {
            let v = as_u64(args.first());
            let s = u32::try_from(as_u64(args.get(1)) & 63).unwrap_or(0);
            Some(Value::Int(v.wrapping_shr(s).cast_signed()))
        }
        ("bits", "wrap_add") => Some(Value::Int(bits::wrap_add(
            as_i64(args.first()),
            as_i64(args.get(1)),
        ))),
        ("bits", "wrap_sub") => Some(Value::Int(
            as_i64(args.first()).wrapping_sub(as_i64(args.get(1))),
        )),
        ("bits", "wrap_mul") => Some(Value::Int(
            as_i64(args.first()).wrapping_mul(as_i64(args.get(1))),
        )),
        ("bits", "add_carry") => {
            let a = u128::from(as_u64(args.first()));
            let b = u128::from(as_u64(args.get(1)));
            let c = u128::from(as_u64(args.get(2)));
            let total = a + b + c;
            let sum = u64::try_from(total & u128::from(u64::MAX)).unwrap_or(0);
            let carry = u64::try_from(total >> 64).unwrap_or(0);
            let mut rec = IndexMap::new();
            rec.insert("sum".to_owned(), Value::Int(sum.cast_signed()));
            rec.insert("carry".to_owned(), Value::Int(carry.cast_signed()));
            Some(Value::Record(rec))
        }
        ("html", "escape") => Some(Value::Text(html::escape(&show_value(
            args.first().unwrap_or(&Value::Void),
        )))),
        ("text", f) => eval_std_text_call(f, args),
        ("stats", f) => eval_std_stats_call(f, args),
        ("json", "parse") => {
            let raw = show_value(args.first().unwrap_or(&Value::Void));
            if json::parse_json(&raw).is_ok() {
                Some(Value::Data {
                    format: "json".to_owned(),
                    raw,
                })
            } else {
                Some(validation_err("", "invalid JSON"))
            }
        }
        ("json", "decode") => {
            let raw = show_value(args.first().unwrap_or(&Value::Void));
            match json::parse_json(&raw) {
                Ok(jv) => Some(json_val_to_vm(jv)),
                Err(_) => Some(validation_err("", "invalid JSON")),
            }
        }
        ("json", "format") => {
            let val = args.first().unwrap_or(&Value::Null);
            Some(Value::Text(vm_val_to_raw_json(val).to_string()))
        }
        ("data", "parse" | "format") => Some(eval_data_call(func, args)),
        ("csv", "parse") => Some(Value::Data {
            format: "csv".to_owned(),
            raw: show_value(args.first().unwrap_or(&Value::Void)),
        }),
        _ => None,
    }
}

fn eval_std_text_call(func: &str, args: &[Value]) -> Option<Value> {
    let first = show_value(args.first().unwrap_or(&Value::Void));
    match func {
        "trim" => Some(Value::Text(text::trim(&first))),
        "upper" => Some(Value::Text(first.to_uppercase())),
        "lower" => Some(Value::Text(first.to_lowercase())),
        "replace" => {
            let from = show_value(args.get(1).unwrap_or(&Value::Void));
            let to = show_value(args.get(2).unwrap_or(&Value::Void));
            Some(Value::Text(text::replace(&first, &from, &to)))
        }
        "join" => {
            let items: Vec<String> = match args.first() {
                Some(Value::List(xs)) => xs.iter().map(show_value).collect(),
                _ => Vec::new(),
            };
            let sep = show_value(args.get(1).unwrap_or(&Value::Void));
            Some(Value::Text(text::join(&items, &sep)))
        }
        "byte_len" => Some(Value::Int(i64::try_from(first.len()).unwrap_or(0))),
        "byte_at" => {
            let idx = match args.get(1) {
                Some(Value::Int(i)) => *i,
                _ => return Some(Value::Int(0)),
            };
            let bytes = first.as_bytes();
            let b = usize::try_from(idx)
                .ok()
                .and_then(|u| bytes.get(u))
                .copied()
                .unwrap_or(0);
            Some(Value::Int(i64::from(b)))
        }
        "split" => {
            let d = show_value(args.get(1).unwrap_or(&Value::Void));
            Some(Value::List(
                text::split(&first, &d)
                    .into_iter()
                    .map(Value::Text)
                    .collect(),
            ))
        }
        _ => None,
    }
}

fn eval_std_stats_call(func: &str, args: &[Value]) -> Option<Value> {
    let fs = extract_floats(args.first());
    match func {
        "mean" => Some(stats::mean(&fs).map_or(Value::Null, Value::Float)),
        "median" => Some(stats::median(&fs).map_or(Value::Null, Value::Float)),
        "variance" => Some(stats::variance(&fs).map_or(Value::Null, Value::Float)),
        "stddev" => Some(stats::stddev(&fs).map_or(Value::Null, Value::Float)),
        _ => None,
    }
}

fn load_p0_snapshots(path: &Path) -> BTreeMap<String, String> {
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    parse_p0_snapshots(&raw)
}

fn parse_p0_snapshots(raw: &str) -> BTreeMap<String, String> {
    let mut entries = BTreeMap::new();
    let mut key: Option<String> = None;
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("== ") {
            if let Some(k) = key.take() {
                entries.insert(k, lines.join("\n"));
                lines.clear();
            }
            key = Some(rest.to_owned());
        } else if let Some(rest) = line.strip_prefix("| ") {
            lines.push(rest.to_owned());
        } else if line == "|" {
            lines.push(String::new());
        }
    }
    if let Some(k) = key {
        entries.insert(k, lines.join("\n"));
    }
    entries
}

fn vm_val_to_log_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Int(i) => serde_json::json!(i),
        Value::Float(f) => serde_json::json!(f),
        Value::Bool(b) => serde_json::json!(b),
        Value::Null | Value::Void => serde_json::Value::Null,
        Value::Text(s) => serde_json::json!(s),
        Value::List(xs) => serde_json::Value::Array(xs.iter().map(vm_val_to_log_json).collect()),
        Value::Record(m) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in m {
                if prpl_constants::is_secret_log_key(k) {
                    obj.insert(k.clone(), serde_json::json!("[REDACTED]"));
                } else {
                    obj.insert(k.clone(), vm_val_to_log_json(val));
                }
            }
            serde_json::Value::Object(obj)
        }
        other => serde_json::json!(show_value(other)),
    }
}

fn eval_data_call(func: &str, args: &[Value]) -> Value {
    match args {
        [error @ Value::Err { .. }, _] => error.clone(),
        [value, Value::Text(format)] if func == "format" => {
            if !is_document_value(value) {
                return validation_err("", "expected a finite scalar, record or list");
            }
            match prpl_stdlib::data::encode(&vm_val_to_raw_json(value), format) {
                Ok(text) => Value::Text(text),
                Err(message) => validation_err("", &message),
            }
        }
        [
            Value::Text(raw) | Value::Data { raw, .. },
            Value::Text(format),
        ] => match prpl_stdlib::data::decode(raw, format) {
            Ok(value) => json_val_to_vm(value),
            Err(message) => validation_err("", &message),
        },
        _ => validation_err("", "expected a value and a format name"),
    }
}

fn is_document_value(value: &Value) -> bool {
    match value {
        Value::Text(_) | Value::Int(_) | Value::Null | Value::Bool(_) => true,
        Value::Float(number) => number.is_finite(),
        Value::Record(fields) => fields.values().all(is_document_value),
        Value::List(items) => items.iter().all(is_document_value),
        _ => false,
    }
}

fn vm_val_to_raw_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Int(i) => serde_json::json!(i),
        Value::Float(f) => serde_json::json!(f),
        Value::Bool(b) => serde_json::json!(b),
        Value::Null | Value::Void => serde_json::Value::Null,
        Value::Text(s) => serde_json::json!(s),
        Value::List(xs) => serde_json::Value::Array(xs.iter().map(vm_val_to_raw_json).collect()),
        Value::Record(m) => {
            let mut obj = serde_json::Map::new();
            for (k, val) in m {
                obj.insert(k.clone(), vm_val_to_raw_json(val));
            }
            serde_json::Value::Object(obj)
        }
        other => serde_json::json!(show_value(other)),
    }
}

fn json_val_to_vm(jv: serde_json::Value) -> Value {
    match jv {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::Text(s),
        serde_json::Value::Array(xs) => Value::List(xs.into_iter().map(json_val_to_vm).collect()),
        serde_json::Value::Object(map) => {
            let mut rec = IndexMap::new();
            for (k, v) in map {
                rec.insert(k, json_val_to_vm(v));
            }
            Value::Record(rec)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_http_request(stream: &std::net::TcpStream) -> Option<Value> {
    use std::io::{BufRead, BufReader, Read};
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return None;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let target = parts.next().unwrap_or("/").to_owned();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_owned(), q.to_owned()),
        None => (target, String::new()),
    };
    let mut headers = IndexMap::new();
    let mut content_len: usize = 0;
    loop {
        let mut hline = String::new();
        if reader.read_line(&mut hline).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = hline.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let lk = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            if lk == "content-length" {
                content_len = val.parse::<usize>().unwrap_or(0).min(1_048_576);
            }
            headers.insert(lk, Value::Text(val));
        }
    }
    let mut body_bytes = vec![0u8; content_len];
    if content_len > 0 {
        let _ = reader.read_exact(&mut body_bytes);
    }
    let body = String::from_utf8_lossy(&body_bytes).into_owned();
    let mut req = IndexMap::new();
    req.insert("method".to_owned(), Value::Text(method));
    req.insert("path".to_owned(), Value::Text(path));
    req.insert("query".to_owned(), Value::Text(query));
    req.insert("body".to_owned(), Value::Text(body));
    req.insert("headers".to_owned(), Value::Record(headers));
    Some(Value::Record(req))
}

#[cfg(not(target_arch = "wasm32"))]
fn extract_http_response(resp: Value) -> (i64, String, String) {
    match resp {
        Value::Record(m) => {
            let st = m.get("status").map_or(200, |v| as_i64(Some(v)));
            let ct = m
                .get("content_type")
                .map_or_else(|| "application/json".to_owned(), show_value);
            let bd = m.get("body").map_or_else(String::new, show_value);
            (st, ct, bd)
        }
        other => (
            200,
            "text/plain; charset=utf-8".to_owned(),
            show_value(&other),
        ),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn http_status_reason(code: i64) -> &'static str {
    match code {
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

#[cfg(test)]
mod document_tests {
    use super::{Value, eval_std_pure_call, validation_err};

    fn json_call(method: &str, value: Value) -> Value {
        eval_std_pure_call("data", method, &[value, Value::Text("json".into())])
            .expect("std/data method")
    }

    #[test]
    fn codecs_preserve_nested_document_values_and_propagate_input_errors() {
        let list = Value::List(vec![
            Value::Null,
            Value::Bool(true),
            Value::Int(42),
            Value::Float(1.25),
            Value::Text("001".into()),
        ]);
        let record = Value::Record([("values".into(), list)].into_iter().collect());
        let Value::Text(raw) = json_call("format", record.clone()) else {
            panic!("expected encoded JSON")
        };
        assert_eq!(json_call("parse", Value::Text(raw.clone())), record);
        assert_eq!(
            json_call(
                "parse",
                Value::Data {
                    raw,
                    format: "json".into()
                }
            ),
            record
        );
        let original = validation_err("rows[2]", "invalid input at source");
        for method in ["parse", "format"] {
            assert_eq!(json_call(method, original.clone()), original);
        }
    }

    #[test]
    fn formatting_rejects_non_document_values_at_any_depth() {
        for value in [
            Value::Float(f64::INFINITY),
            Value::Void,
            Value::List(vec![Value::Float(f64::NAN)]),
            Value::Record([("value".into(), Value::Void)].into_iter().collect()),
        ] {
            assert_eq!(
                json_call("format", value),
                validation_err("", "expected a finite scalar, record or list")
            );
        }
    }
}
