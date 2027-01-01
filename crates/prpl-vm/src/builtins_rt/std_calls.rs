//! Stateful module dispatch, logging, runtime metrics, and HTTP calls.

use super::read_process_rss_bytes;
#[cfg(not(target_arch = "wasm32"))]
use crate::eval::as_i64;
use crate::eval::{Control, Vm};
use crate::value::{Value, VmFault, show_value};
use indexmap::IndexMap;
use std::collections::BTreeMap;

impl Vm<'_> {
    fn eval_std_fs_state(
        &mut self,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match func {
            "lock_directory" => self.lock_directory(args, line).map(Some),
            "modified_seconds" => self.modified_seconds(args, line).map(Some),
            "sha256" => self.file_digest(args, line).map(Some),
            _ => Ok(self.eval_std_fs(func, args)),
        }
    }

    pub(super) fn eval_std_state_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match module {
            "fs" => self.eval_std_fs_state(func, args, line),
            "queue" => self.eval_std_queue_call(func, args, line),
            "board" => self.eval_std_board_call(func, args, line),
            "log" => self.eval_std_log_call(func, args, line),
            "regex" => self.eval_std_regex(func, args, line),
            "http" => self.eval_std_http_call(func, args, line),
            "net" => Ok(self.eval_std_net_call(func, args)),
            "testing" => self.eval_std_testing_call(func, args, line),
            "os" => {
                if func == "run" {
                    if self.cfg.sandbox_fs {
                        Ok(Some(super::io::io_error("os.run blocked by sandbox")))
                    } else {
                        Ok(Some(eval_os_run(args)))
                    }
                } else {
                    Ok(self.eval_std_os_ext(func, args))
                }
            }
            _ => Ok(self.eval_std_host_call(module, func, args)),
        }
    }

    fn eval_std_log_call(
        &mut self,
        func: &str,
        args: &[Value],
        source_line: usize,
    ) -> Result<Option<Value>, Control> {
        if func == "set_level" {
            let lvl = args.first().map_or_else(String::new, show_value);
            let Some(parsed) = parse_strict_log_level(&lvl) else {
                return Ok(Some(Value::Err {
                    kind: "LogError".to_owned(),
                    message: prpl_diag::native::INVALID_LOG_LEVEL.to_owned(),
                    fields: BTreeMap::new(),
                }));
            };
            self.log_level = parsed;
            return Ok(Some(Value::Void));
        }
        if func == "child" {
            let out = match args.first() {
                Some(Value::Record(r)) => Value::Record(r.clone()),
                _ => Value::Record(IndexMap::new()),
            };
            return Ok(Some(out));
        }
        let level_num: u8 = match func {
            "debug" => 20,
            "info" => 30,
            "warn" => 40,
            "error" => 50,
            _ => return Ok(None),
        };
        if level_num < self.log_level {
            return Ok(Some(Value::Text(String::new())));
        }
        let msg = args.first().map_or_else(String::new, show_value);
        let mut obj = IndexMap::new();
        obj.insert("level".to_owned(), Value::Int(i64::from(level_num)));
        let time = if self.cfg.test_mode {
            0
        } else {
            i64::try_from(crate::eval::vm_unix_ns() / 1_000_000).unwrap_or(0)
        };
        obj.insert("time".to_owned(), Value::Int(time));
        obj.insert("msg".to_owned(), Value::Text(msg));
        if !self.otel_trace_id.is_empty() {
            obj.insert(
                "trace_id".to_owned(),
                Value::Text(self.otel_trace_id.clone()),
            );
        }
        if let Some(span_id) = self.otel_stack.last() {
            obj.insert("span_id".to_owned(), Value::Text(span_id.clone()));
        }
        let line = super::json_output::log(&obj, args.get(1));
        if self.cfg.test_mode {
            self.stderr.push_str(&line);
            self.stderr.push('\n');
        } else {
            self.write_line(&line, source_line)?;
        }
        Ok(Some(Value::Text(line)))
    }

    fn http_method_verb(func: &str) -> Option<&'static str> {
        match func {
            "post" => Some("POST"),
            "put" => Some("PUT"),
            "patch" => Some("PATCH"),
            "head" => Some("HEAD"),
            "options" => Some("OPTIONS"),
            "delete" => Some("DELETE"),
            _ => None,
        }
    }

    fn eval_std_http_call(
        &mut self,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(built) = super::http_helpers::eval_http_builder(func, args)
            .or_else(|| super::http_url_ws::eval_http_url_ws(func, args))
        {
            return Ok(Some(built));
        }
        if let Some(verb) = Self::http_method_verb(func) {
            return self.eval_http_method(verb, args, line).map(Some);
        }
        match func {
            "Router" => self.compile_http_router(args, line).map(Some),
            "route" => Ok(Some(self.resolve_http_route(args))),
            "get" => self.eval_http_get(args, line).map(Some),
            "request" => self.eval_http_request(args, line).map(Some),
            "fetch" => self.eval_http_fetch(args, false, line).map(Some),
            "fetch_stream" => self.eval_http_fetch(args, true, line).map(Some),
            "serve_fixed" => Ok(Some(Value::Err {
                kind: "HttpError".to_owned(),
                message: prpl_diag::runtime::FIXED_HTTP_NATIVE_ONLY.to_owned(),
                fields: BTreeMap::new(),
            })),
            "serve" => self.eval_http_serve(args, line).map(Some),
            _ => self.eval_http_ext(func, args, line),
        }
    }

    fn eval_std_host_call(&mut self, module: &str, func: &str, args: &[Value]) -> Option<Value> {
        match (module, func) {
            ("db", "query" | "query_with" | "exec" | "redis" | "copy_in" | "listen" | "notify") => {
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
            ("ble" | "wifi" | "mqtt" | "coap" | "quic" | "grpc", _) => {
                super::wave_c3_calls::eval_proto_transport(&mut self.net_state, module, func, args)
            }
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
                Value::Text(rule) | Value::JsonText(rule) => Ok(rule.as_str()),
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
        let [
            Value::Int(id),
            Value::Text(method) | Value::JsonText(method),
            Value::Text(path) | Value::JsonText(path),
        ] = args
        else {
            return Value::Int(-1);
        };
        let result = usize::try_from(*id)
            .ok()
            .and_then(|i| self.http_routers.get(i))
            .and_then(|router| router.lookup(method, path));
        Value::Int(result.and_then(|i| i64::try_from(i).ok()).unwrap_or(-1))
    }

    fn eval_http_get(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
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
        if url.starts_with("http://") || url.starts_with("https://") {
            return Ok(super::http_client_vm::send_live_http(
                &mut self.http_pool,
                "GET",
                &url,
                None,
                None,
                5000,
            ));
        }
        Ok(unavailable(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE))
    }

    fn eval_http_method(
        &mut self,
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
                &mut self.http_pool,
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

    fn eval_http_fetch(
        &mut self,
        args: &[Value],
        stream: bool,
        line: usize,
    ) -> Result<Value, Control> {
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
                super::http_client_vm::send_fetch_stream(&mut self.http_pool, &url, init)
            } else {
                super::http_client_vm::send_fetch(&mut self.http_pool, &url, init)
            })
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = stream;
            Ok(unavailable(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE))
        }
    }

    fn eval_http_request(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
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
                &mut self.http_pool,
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
        stream.set_nonblocking(true)?;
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
    pub(super) fn http_available(&self) -> u64 {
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
        mut resp: Value,
        limits: super::http_input::Limits<'_>,
        line: usize,
    ) -> Result<(), Control> {
        if let Value::Record(fields) = &resp
            && let Some(urls) = limits.relays
            && fields
                .get("relay_index")
                .is_some_and(|v| !matches!(v, Value::Null))
        {
            super::http_pool::relay(stream, urls, fields);
        } else if let Value::Record(fields) = &resp
            && let Some(Value::Text(leaf) | Value::JsonText(leaf)) = fields.get("download")
        {
            self.download(stream, limits.downloads, leaf, line)?;
        } else if let Some((op, head, is_chunked)) =
            super::http_helpers::take_live_stream_response(&mut resp, http_status_reason)
        {
            use std::io::Write;
            let mut writer = PollingStream::new(&stream, HTTP_IO_TIMEOUT);
            let _ = writer
                .write_all(head.as_bytes())
                .and_then(|()| writer.flush());
            if let Ok(c) = stream.try_clone() {
                let s = if is_chunked {
                    crate::eval::StreamHttpSink::Chunked(c)
                } else {
                    crate::eval::StreamHttpSink::Sse(c)
                };
                self.stream_to_http(op, s)?;
            }
            if is_chunked {
                let _ = writer.write_all(b"0\r\n\r\n").and_then(|()| writer.flush());
            }
        } else {
            send_response(&stream, resp);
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
            let reader = PollingStream::new(&stream, HTTP_IO_TIMEOUT);
            let (req, reserved, _upload) =
                match super::http_input::request(&mut rows, reader, limits, available) {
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
            if handler_failed(&response) {
                super::http_input::reject(stream, prpl_constants::http::HANDLER_ERROR);
                self.complete_request(start_steps, max_requests);
                pending = limits.maintenance.filter(|_| max_requests <= 0);
                continue;
            }
            let response = response?;
            let drain = matches!(&response, Value::Record(fields)
                if fields.get("drain_maintenance") == Some(&Value::Bool(true)));
            self.reply_http(stream, response, limits, line)?;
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
fn handler_failed(result: &Result<Value, Control>) -> bool {
    // The test runner's step budget applies to the whole process.
    matches!(result, Err(Control::Fault(fault)) if fault.code != prpl_diag::code::F006)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn response_headers(resp: &Value) -> String {
    use std::fmt::Write;
    let mut lines = String::new();
    let Value::Record(fields) = resp else {
        return lines;
    };
    let Some(Value::Record(headers)) = fields.get("headers") else {
        return lines;
    };
    for (name, value) in headers {
        if !super::http_input::valid_token(name)
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "connection" | "transfer-encoding" | "content-type" | "content-length"
            )
        {
            continue;
        }
        let value = show_value(value);
        if super::http_input::valid_header_value(&value) {
            let _ = write!(lines, "{name}: {value}\r\n");
        }
    }
    lines
}

#[cfg(not(target_arch = "wasm32"))]
const POLL_INITIAL_BACKOFF: std::time::Duration = std::time::Duration::from_millis(1);
#[cfg(not(target_arch = "wasm32"))]
const POLL_MAX_BACKOFF: std::time::Duration = std::time::Duration::from_millis(16);
#[cfg(not(target_arch = "wasm32"))]
const HTTP_IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(not(target_arch = "wasm32"))]
struct PollingStream<'a> {
    stream: &'a std::net::TcpStream,
    deadline: std::time::Instant,
}

#[cfg(not(target_arch = "wasm32"))]
impl<'a> PollingStream<'a> {
    fn new(stream: &'a std::net::TcpStream, timeout: std::time::Duration) -> Self {
        let now = std::time::Instant::now();
        Self {
            stream,
            deadline: now.checked_add(timeout).unwrap_or(now),
        }
    }

    fn poll<T>(&self, mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
        let mut backoff = POLL_INITIAL_BACKOFF;
        loop {
            match op() {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    let remaining = self
                        .deadline
                        .saturating_duration_since(std::time::Instant::now());
                    if remaining.is_zero() {
                        return Err(std::io::Error::from(std::io::ErrorKind::TimedOut));
                    }
                    std::thread::sleep(backoff.min(remaining));
                    backoff = backoff.saturating_mul(2).min(POLL_MAX_BACKOFF);
                }
                other => return other,
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::io::Read for PollingStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut stream = self.stream;
        self.poll(|| std::io::Read::read(&mut stream, buf))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::io::Write for PollingStream<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut stream = self.stream;
        self.poll(|| std::io::Write::write(&mut stream, buf))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut stream = self.stream;
        self.poll(|| std::io::Write::flush(&mut stream))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn send_response(stream: &std::net::TcpStream, resp: Value) {
    use std::io::Write;
    let mut writer = PollingStream::new(stream, HTTP_IO_TIMEOUT);
    if let Value::Record(ref fields) = resp {
        if let Some(sse) = fields.get("sse") {
            let status = match fields.get("status") {
                Some(Value::Int(s)) => *s,
                _ => 200,
            };
            if (100..=599).contains(&status) {
                let wire = super::http_helpers::format_sse_wire(sse);
                let head = format!(
                    "HTTP/1.1 {status} {}\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                    http_status_reason(status)
                );
                let _ = writer.write_all(head.as_bytes());
                let _ = writer.write_all(wire.as_bytes());
                let _ = writer.flush();
                return;
            }
        } else if let Some(chunks) = fields.get("stream") {
            let status = match fields.get("status") {
                Some(Value::Int(s)) => *s,
                _ => 200,
            };
            let ct = match fields.get("content_type") {
                Some(Value::Text(s) | Value::JsonText(s)) if !s.is_empty() => s.as_str(),
                _ => "application/octet-stream",
            };
            if (100..=599).contains(&status) && super::http_input::valid_header_value(ct) {
                let wire = super::http_helpers::format_chunked_wire(chunks);
                let head = format!(
                    "HTTP/1.1 {status} {}\r\nContent-Type: {ct}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                    http_status_reason(status)
                );
                let _ = writer.write_all(head.as_bytes());
                let _ = writer.write_all(wire.as_bytes());
                let _ = writer.flush();
                return;
            }
        }
    }
    let (status, content_type, resp_body, headers) = extract_http_response(resp);
    let reason = http_status_reason(status);
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n",
        resp_body.len()
    );
    let _ = writer.write_all(head.as_bytes());
    let _ = writer.write_all(&resp_body);
    let _ = writer.flush();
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

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn extract_http_response(resp: Value) -> (i64, String, Vec<u8>, String) {
    let headers = response_headers(&resp);
    match resp {
        Value::Record(m) => {
            let st = m.get("status").map_or(200, |v| as_i64(Some(v)));
            let ct = m
                .get("content_type")
                .map_or_else(|| "application/json".to_owned(), show_value);
            let body = match m.get("body_base64") {
                Some(Value::Text(s) | Value::JsonText(s)) => {
                    prpl_stdlib::encoding::base64_decode_bytes(s).ok()
                }
                Some(_) => None,
                None => Some(
                    m.get("body")
                        .map_or_else(String::new, show_value)
                        .into_bytes(),
                ),
            };
            if let Some(bytes) = body
                && (100..=599).contains(&st)
                && super::http_input::valid_header_value(&ct)
            {
                (st, ct, bytes, headers)
            } else {
                (500, "text/plain".into(), Vec::new(), String::new())
            }
        }
        other => (
            200,
            "text/plain; charset=utf-8".to_owned(),
            show_value(&other).into_bytes(),
            headers,
        ),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn http_status_reason(code: i64) -> &'static str {
    super::http_client_vm::status_reason(code)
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

fn parse_strict_log_level(raw: &str) -> Option<u8> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "debug" | "trace" => Some(20),
        "info" => Some(30),
        "warn" | "warning" => Some(40),
        "error" => Some(50),
        "silent" | "off" => Some(100),
        _ => None,
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    #[test]
    fn nonblocking_polling_stream_handles_timeout_and_delayed_read_write() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local addr");
        let mut client = TcpStream::connect(addr).expect("connect loopback");
        let mut accepted = Vm::accept_http(&listener, false).expect("accept nonblocking");

        let mut probe = [0u8; 8];
        let direct_err = accepted.read(&mut probe).expect_err("must be nonblocking");
        assert_eq!(direct_err.kind(), ErrorKind::WouldBlock);

        let start = Instant::now();
        let mut poller = PollingStream::new(&accepted, Duration::from_millis(35));
        let timeout_err = poller.read(&mut probe).expect_err("must time out");
        assert_eq!(timeout_err.kind(), ErrorKind::TimedOut);
        assert!(start.elapsed() >= Duration::from_millis(30));

        let writer_handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            client.write_all(b"ping").expect("client write");
            let mut reply = [0u8; 4];
            client.read_exact(&mut reply).expect("client read");
            reply
        });

        let mut poller = PollingStream::new(&accepted, Duration::from_millis(500));
        let mut buf = [0u8; 4];
        poller.read_exact(&mut buf).expect("delayed read");
        assert_eq!(&buf, b"ping");
        poller.write_all(b"pong").expect("nonblocking write");
        poller.flush().expect("flush");

        assert_eq!(&writer_handle.join().expect("client join"), b"pong");
    }
}
