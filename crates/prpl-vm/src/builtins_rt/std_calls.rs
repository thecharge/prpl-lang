//! Stateful module dispatch, logging, runtime metrics, and HTTP calls.

use super::read_process_rss_bytes;
#[cfg(not(target_arch = "wasm32"))]
use crate::eval::as_i64;
use crate::eval::{Control, Vm};
use crate::value::{Value, VmFault, show_value};
use indexmap::IndexMap;
use std::collections::BTreeMap;

impl Vm<'_> {
    pub(super) fn eval_std_state_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match module {
            "fs" if func == "lock_directory" => self.lock_directory(args, line).map(Some),
            "fs" if func == "modified_seconds" => self.modified_seconds(args, line).map(Some),
            "fs" if func == "sha256" => self.file_digest(args, line).map(Some),
            "queue" => self.eval_std_queue_call(func, args, line),
            "board" => self.eval_std_board_call(func, args, line),
            "log" => Ok(self.eval_std_log_call(func, args)),
            "http" => self.eval_std_http_call(func, args, line),
            "testing" => self.eval_std_testing_call(func, args, line),
            "os" if func == "run" => Ok(Some(eval_os_run(args))),
            _ => Ok(self.eval_std_host_call(module, func, args)),
        }
    }

    fn eval_std_log_call(&mut self, func: &str, args: &[Value]) -> Option<Value> {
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

    fn eval_std_http_call(
        &mut self,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(built) = super::http_helpers::eval_http_builder(func, args) {
            return Ok(Some(built));
        }
        match func {
            "Router" => self.compile_http_router(args, line).map(Some),
            "route" => Ok(Some(self.resolve_http_route(args))),
            "get" => self.eval_http_get(args, line).map(Some),
            "post" => self.eval_http_method("POST", args, line).map(Some),
            "put" => self.eval_http_method("PUT", args, line).map(Some),
            "delete" => self.eval_http_method("DELETE", args, line).map(Some),
            "request" => self.eval_http_request(args, line).map(Some),
            "fetch" => self.eval_http_fetch(args, false, line).map(Some),
            "fetch_stream" => self.eval_http_fetch(args, true, line).map(Some),
            "serve_fixed" => Ok(Some(Value::Err {
                kind: "HttpError".to_owned(),
                message: prpl_diag::runtime::FIXED_HTTP_NATIVE_ONLY.to_owned(),
                fields: BTreeMap::new(),
            })),
            "serve" => self.eval_http_serve(args, line).map(Some),
            _ => Ok(None),
        }
    }

    fn eval_std_host_call(&mut self, module: &str, func: &str, args: &[Value]) -> Option<Value> {
        match (module, func) {
            ("db", "query" | "query_with" | "exec" | "redis") => {
                Some(Self::eval_std_db(func, args))
            }
            ("probe", "steps") => Some(Value::Int(
                i64::try_from(self.probe.steps).unwrap_or(i64::MAX),
            )),
            ("probe", "bytes") => Some(Value::Int(
                i64::try_from(self.probe.bytes).unwrap_or(i64::MAX),
            )),
            ("mem", "used") => Some(Value::Int(
                i64::try_from(self.live_bytes).unwrap_or(i64::MAX),
            )),
            ("mem", "peak") => Some(Value::Int(
                i64::try_from(self.peak_bytes).unwrap_or(i64::MAX),
            )),
            ("mem", "rss_bytes") => Some(Value::Int(read_process_rss_bytes(self.peak_bytes))),
            ("meta", name) => module_metadata(name),
            ("fs", _) => self.eval_std_fs(func, args),
            ("regex", _) => self.eval_std_regex(func, args),
            _ => None,
        }
    }

    fn compile_http_router(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let invalid = || {
            Control::Fault(VmFault::new(
                prpl_diag::code::F005,
                line,
                prpl_diag::expressions::ROUTER_RULES,
            ))
        };
        let [Value::List(items)] = args else {
            return Err(invalid());
        };
        let rules = items
            .iter()
            .map(|value| match value {
                Value::Text(rule) => Ok(rule.as_str()),
                _ => Err(invalid()),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let router = prpl_stdlib::router::Router::compile(rules).ok_or_else(invalid)?;
        let index = self
            .http_routers
            .iter()
            .position(|old| old == &router)
            .unwrap_or_else(|| {
                self.http_routers.push(router);
                self.http_routers.len() - 1
            });
        Ok(Value::Int(i64::try_from(index).unwrap_or(-1)))
    }

    fn resolve_http_route(&self, args: &[Value]) -> Value {
        let [Value::Int(id), Value::Text(method), Value::Text(path)] = args else {
            return Value::Int(-1);
        };
        let result = usize::try_from(*id)
            .ok()
            .and_then(|i| self.http_routers.get(i))
            .and_then(|router| router.lookup(method, path));
        Value::Int(result.and_then(|i| i64::try_from(i).ok()).unwrap_or(-1))
    }

    fn eval_http_get(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        let url = show_value(args.first().unwrap_or(&Value::Void));
        if let Some(mock) = self.http_mocks.get(&url).cloned() {
            if mock.down {
                let mut fields = BTreeMap::new();
                fields.insert("url".to_owned(), Value::Text(url.clone()));
                return Ok(Value::Err {
                    kind: "HttpError".to_owned(),
                    message: prpl_diag::runtime::http_down(&url),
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
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::unit_http_get(tname, &url),
            )));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if url.starts_with("http://") {
            return Ok(super::http_client_vm::send_live_http(
                "GET", &url, None, None, 5000,
            ));
        }
        Ok(unavailable(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE))
    }

    fn eval_http_method(
        &self,
        method: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
        let url = show_value(args.first().unwrap_or(&Value::Void));
        if self.http_mocks.contains_key(&url) || self.cfg.forbid_io {
            return self.eval_http_get(args, line);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let body = args.get(1).map(show_value);
            Ok(super::http_client_vm::send_live_http(
                method,
                &url,
                None,
                body.as_deref(),
                5000,
            ))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = method;
            Ok(unavailable(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE))
        }
    }

    fn eval_std_db(func: &str, args: &[Value]) -> Value {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (func, args);
            unavailable(prpl_diag::native::DB_DRIVER_UNAVAILABLE)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if func == "redis" {
                let addr = show_value(args.first().unwrap_or(&Value::Void));
                let cmd = match args.get(1) {
                    Some(Value::List(xs)) => xs.as_slice(),
                    _ => &[],
                };
                return super::db_client_vm::redis_cmd(&addr, cmd);
            }
            if func == "copy_in" && args.len() >= 3 {
                return super::db_client_vm::pg_copy_in(
                    &show_value(&args[0]),
                    &show_value(&args[1]),
                    &show_value(&args[2]),
                );
            }
            if func == "listen" && args.len() >= 2 {
                let timeout_ms = match args.get(2) {
                    Some(Value::Int(ms)) if *ms >= 0 => (*ms).cast_unsigned(),
                    _ => 500,
                };
                return super::db_client_vm::pg_listen(
                    &show_value(&args[0]),
                    &show_value(&args[1]),
                    timeout_ms,
                );
            }
            if func == "notify" && args.len() >= 3 {
                let params = [
                    Value::Text(show_value(&args[1])),
                    Value::Text(show_value(&args[2])),
                ];
                return super::db_client_vm::pg_run(
                    &show_value(&args[0]),
                    "SELECT pg_notify($1, $2)",
                    Some(&params),
                    false,
                );
            }
            if args.len() < 2 {
                return unavailable(prpl_diag::native::DB_DRIVER_UNAVAILABLE);
            }
            let dsn = show_value(&args[0]);
            let sql = show_value(&args[1]);
            let params = match args.get(2) {
                Some(Value::List(xs)) => Some(xs.as_slice()),
                _ => None,
            };
            super::db_client_vm::pg_run(&dsn, &sql, params, func != "exec")
        }
    }

    fn eval_http_fetch(&self, args: &[Value], stream: bool, line: usize) -> Result<Value, Control> {
        let url = show_value(args.first().unwrap_or(&Value::Void));
        if self.http_mocks.contains_key(&url) || self.cfg.forbid_io {
            return self.eval_http_get(&[Value::Text(url)], line);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let init = match args.get(1) {
                Some(Value::Record(r)) => Some(r),
                _ => None,
            };
            Ok(if stream {
                super::http_client_vm::send_fetch_stream(&url, init)
            } else {
                super::http_client_vm::send_fetch(&url, init)
            })
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = stream;
            Ok(unavailable(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE))
        }
    }

    fn eval_http_request(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        let Some(Value::Record(opts)) = args.first() else {
            return Ok(unavailable(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE));
        };
        let url = opts.get("url").map(show_value).unwrap_or_default();
        if self.http_mocks.contains_key(&url) || self.cfg.forbid_io {
            return self.eval_http_get(&[Value::Text(url)], line);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let method = opts
                .get("method")
                .map(show_value)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "GET".to_owned());
            let body = opts.get("body").map(show_value);
            let hdrs = match opts.get("headers") {
                Some(Value::Record(r)) => Some(r),
                _ => None,
            };
            let timeout = match opts.get("timeout_ms") {
                Some(Value::Int(ms)) if *ms > 0 => (*ms).cast_unsigned(),
                _ => 5000,
            };
            Ok(super::http_client_vm::send_live_http(
                &method,
                &url,
                hdrs,
                body.as_deref(),
                timeout,
            ))
        }
        #[cfg(target_arch = "wasm32")]
        {
            Ok(unavailable(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE))
        }
    }

    fn eval_http_serve(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::unit_http_serve(tname),
            )));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = args;
            return Ok(Value::Err {
                kind: "HttpError".to_owned(),
                message: prpl_diag::runtime::HTTP_BROWSER_UNAVAILABLE.to_owned(),
                fields: BTreeMap::new(),
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.serve_host(args, line)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn maintenance_event(
        &mut self,
        callback: &Value,
        line: usize,
    ) -> Result<Option<bool>, Control> {
        self.push_mem_scope();
        let result = self.invoke_value(callback.clone(), vec![], line);
        self.pop_mem_scope(0);
        Ok(match result? {
            Value::Bool(more) => Some(more),
            _ => None,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn maintenance_error() -> Value {
        Value::Err {
            kind: "HttpError".to_owned(),
            message: prpl_diag::native::HTTP_MAINTENANCE_FAILED.to_owned(),
            fields: BTreeMap::new(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn accept_http(
        listener: &std::net::TcpListener,
        polling: bool,
    ) -> std::io::Result<std::net::TcpStream> {
        listener.set_nonblocking(polling)?;
        let (stream, _) = listener.accept()?;
        if polling {
            stream.set_nonblocking(false)?;
        }
        Ok(stream)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_http(&mut self, callback: &Value, maximum: i64, line: usize) -> Result<bool, Control> {
        loop {
            let start = self.active_steps();
            let more = self.maintenance_event(callback, line)?;
            self.complete_request(start, maximum);
            if more != Some(true) {
                return Ok(more.is_some());
            }
        }
    }

    // Only the unbounded listener supplies a pending callback. Poll between jobs.
    #[cfg(not(target_arch = "wasm32"))]
    fn next_http(
        &mut self,
        listener: &std::net::TcpListener,
        mut pending: Option<&Value>,
        line: usize,
    ) -> Result<Result<std::net::TcpStream, Value>, Control> {
        loop {
            match Self::accept_http(listener, pending.is_some()) {
                Ok(stream) => return Ok(Ok(stream)),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && pending.is_some() => {
                    let start = self.active_steps();
                    let Some(callback) = pending.take() else {
                        continue;
                    };
                    match self.maintenance_event(callback, line)? {
                        Some(true) => pending = Some(callback),
                        Some(false) => {}
                        None => return Ok(Err(Self::maintenance_error())),
                    }
                    self.complete_request(start, 0);
                }
                Err(e) => {
                    return Ok(Err(Value::Err {
                        kind: "HttpError".to_owned(),
                        message: prpl_diag::runtime::http_accept(&e),
                        fields: BTreeMap::new(),
                    }));
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn http_available(&self) -> u64 {
        self.boundaries.iter().fold(
            self.cfg
                .global_mem_budget
                .unwrap_or(u64::MAX)
                .saturating_sub(self.live_bytes),
            |n, b| n.min(b.limit_bytes.saturating_sub(b.used_bytes)),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn reply_http(
        &mut self,
        stream: std::net::TcpStream,
        resp: Value,
        downloads: Option<&str>,
        line: usize,
    ) -> Result<(), Control> {
        if let Value::Record(fields) = &resp
            && let Some(Value::Text(leaf)) = fields.get("download")
        {
            self.download(stream, downloads, leaf, line)?;
        } else {
            send_response(stream, resp);
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn serve_host(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        use std::net::TcpListener;

        let addr = show_value(args.first().unwrap_or(&Value::Void));
        let Some(handler) = args.get(1).cloned() else {
            return Ok(Value::Err {
                kind: "HttpError".to_owned(),
                message: prpl_diag::runtime::HTTP_HANDLER_ARGUMENTS.to_owned(),
                fields: BTreeMap::new(),
            });
        };
        let max_requests = args.get(2).map_or(0_i64, |v| as_i64(Some(v)));
        let Some(limits) =
            super::http_input::Limits::parse(args.get(3)).filter(|_| args.len() <= 4)
        else {
            return Ok(Value::Err {
                kind: "HttpError".to_owned(),
                message: prpl_diag::native::HTTP_INVALID_LIMITS.to_owned(),
                fields: BTreeMap::new(),
            });
        };
        if let Some(callback) = limits.startup
            && !self.start_http(callback, max_requests, line)?
        {
            return Ok(Self::maintenance_error());
        }
        let listener = match TcpListener::bind(&addr) {
            Ok(l) => l,
            Err(e) => {
                return Ok(Value::Err {
                    kind: "HttpError".to_owned(),
                    message: prpl_diag::runtime::http_bind(&addr, &e),
                    fields: BTreeMap::new(),
                });
            }
        };
        self.drive_http(&listener, limits, &handler, max_requests, line)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn drive_http(
        &mut self,
        listener: &std::net::TcpListener,
        limits: super::http_input::Limits<'_>,
        handler: &Value,
        max_requests: i64,
        line: usize,
    ) -> Result<Value, Control> {
        let mut rows = crate::float_row::LiveRows::default();
        let mut served: i64 = 0;
        let mut pending = limits
            .startup
            .and(limits.maintenance)
            .filter(|_| max_requests <= 0);
        while max_requests <= 0 || served < max_requests {
            let stream = match self.next_http(listener, pending.take(), line)? {
                Ok(stream) => stream,
                Err(error) => return Ok(error),
            };
            let available = self.http_available();
            let timeout = Some(std::time::Duration::from_secs(5));
            let _ = stream.set_read_timeout(timeout);
            let _ = stream.set_write_timeout(timeout);
            let (req, reserved, _upload) =
                match super::http_input::request(&mut rows, &stream, limits, available) {
                    Ok(req) => req,
                    Err(response) => {
                        pending = limits.maintenance.filter(|_| max_requests <= 0);
                        super::http_input::reject(stream, response);
                        continue;
                    }
                };
            let start_steps = self.active_steps();
            self.push_mem_scope();
            let response = self
                .charge_alloc(reserved, line)
                .and_then(|()| self.invoke_value(handler.clone(), vec![req], line));
            self.pop_mem_scope(0);
            let response = response?;
            let drain = matches!(&response, Value::Record(fields)
                if fields.get("drain_maintenance") == Some(&Value::Bool(true)));
            self.reply_http(stream, response, limits.downloads, line)?;
            served += 1;
            self.complete_request(start_steps, max_requests);
            // Finite programs still charge the complete drain to their original budget.
            if max_requests <= 0 && !drain {
                pending = limits.maintenance;
            } else if let Some(callback) = limits.maintenance
                && !self.start_http(callback, max_requests, line)?
            {
                return Ok(Self::maintenance_error());
            }
        }
        Ok(Value::Int(served))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn send_response(mut stream: std::net::TcpStream, resp: Value) {
    use std::io::Write;
    if let Value::Record(ref fields) = resp {
        if let Some(sse) = fields.get("sse") {
            let status = match fields.get("status") {
                Some(Value::Int(s)) => *s,
                _ => 200,
            };
            let wire = super::http_helpers::format_sse_wire(sse);
            let head = format!(
                "HTTP/1.1 {status} {}\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                http_status_reason(status)
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(wire.as_bytes());
            let _ = stream.flush();
            return;
        }
        if let Some(chunks) = fields.get("stream") {
            let status = match fields.get("status") {
                Some(Value::Int(s)) => *s,
                _ => 200,
            };
            let ct = match fields.get("content_type") {
                Some(Value::Text(s)) if !s.is_empty() => s.as_str(),
                _ => "application/octet-stream",
            };
            let wire = super::http_helpers::format_chunked_wire(chunks);
            let head = format!(
                "HTTP/1.1 {status} {}\r\nContent-Type: {ct}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                http_status_reason(status)
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(wire.as_bytes());
            let _ = stream.flush();
            return;
        }
    }
    let (status, content_type, resp_body) = extract_http_response(resp);
    let reason = http_status_reason(status);
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp_body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(resp_body.as_bytes());
    let _ = stream.flush();
}

fn module_metadata(name: &str) -> Option<Value> {
    match name {
        "version" => Some(Value::Text(prpl_stdlib::PRPL_VERSION.to_owned())),
        "author" => Some(Value::Text(prpl_stdlib::PRPL_AUTHOR.to_owned())),
        "about" => Some(Value::Text(prpl_stdlib::PRPL_ABOUT.to_owned())),
        "license" => Some(Value::Text(prpl_stdlib::PRPL_LICENSE.to_owned())),
        "git_rev" => Some(Value::Text("dev".to_owned())),
        "lock_sha256" => Some(Value::Text(
            "0000000000000000000000000000000000000000000000000000000000000000".to_owned(),
        )),
        _ => None,
    }
}

fn vm_val_to_log_json(v: &Value) -> serde_json::Value {
    match v {
        Value::InputList(xs) => {
            serde_json::Value::Array(xs.iter().map(vm_val_to_log_json).collect())
        }
        Value::FloatList(xs) => serde_json::json!(xs.as_ref()),
        Value::Unsigned(i) => serde_json::json!(i),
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
        409 => "Conflict",
        413 => "Payload Too Large",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

fn unavailable(message: &str) -> Value {
    Value::Err {
        kind: prpl_diag::native::UNIMPLEMENTED_ERROR.to_owned(),
        message: message.to_owned(),
        fields: BTreeMap::new(),
    }
}

fn eval_os_run(args: &[Value]) -> Value {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = args;
        return unavailable("os.run is not available on wasm32");
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let cmd = args.first().map_or_else(String::new, show_value);
        let mut cmd_args = Vec::new();
        if let Some(Value::List(items)) = args.get(1) {
            for it in items {
                cmd_args.push(show_value(it));
            }
        }
        let mut rec = IndexMap::new();
        match std::process::Command::new(&cmd).args(&cmd_args).output() {
            Ok(out) => {
                let code = i64::from(out.status.code().unwrap_or(-1));
                let mut combined = String::from_utf8_lossy(&out.stdout).into_owned();
                if !out.stderr.is_empty() {
                    combined.push_str(&String::from_utf8_lossy(&out.stderr));
                }
                rec.insert("exit".to_owned(), Value::Int(code));
                rec.insert("stdout".to_owned(), Value::Text(combined));
            }
            Err(e) => {
                rec.insert("exit".to_owned(), Value::Int(-1));
                rec.insert("stdout".to_owned(), Value::Text(e.to_string()));
            }
        }
        Value::Record(rec)
    }
}
