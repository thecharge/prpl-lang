//! Runtime built-in and `std/*` execution helpers for `prpl-vm`.

use crate::eval::{
    Control, HttpMockEntry, Vm, VmConfig, as_f64, as_i64, as_u64, extract_floats, run_program,
    validation_err,
};
use crate::value::{StreamOp, Value, VmFault, show_value};
use indexmap::IndexMap;
use prpl_stdlib::{
    MvccBoard, RingBuf, bits, checked_div_i64, checked_float_to_i64, floor_f64, html, json,
    round_f64, sort_f64, stats, text, tree_sum_f64, unicode_scalar_len, utf8_byte_len,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

impl Vm<'_> {
    pub(crate) fn eval_std_call(
        &mut self,
        module: &str,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(v) = eval_std_pure_call(module, func, args) {
            return Ok(Some(v));
        }
        self.eval_std_state_call(module, func, args, line)
    }

    fn eval_std_state_call(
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
        self.eval_std_io_testing_call(module, func, args, line)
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

    pub(crate) fn eval_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        if let Some(v) = self.eval_io_and_core_builtin(name, args, line)? {
            return Ok(Some(v));
        }
        if let Some(v) = eval_math_builtin(name, args, line)? {
            return Ok(Some(v));
        }
        self.eval_collection_builtin(name, args, line)
    }

    fn eval_io_and_core_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match name {
            "print" => {
                let rendered: Vec<String> = args.iter().map(show_value).collect();
                self.stdout.push_str(&rendered.join(" "));
                self.stdout.push('\n');
                Ok(Some(Value::Void))
            }
            "assert" => {
                if !matches!(args.first(), Some(Value::Bool(true))) {
                    let msg = args
                        .get(1)
                        .map_or_else(|| "assertion failed".to_owned(), show_value);
                    return Err(Control::Fault(VmFault::new("F001", line, msg)));
                }
                Ok(Some(Value::Void))
            }
            "len" => {
                let n = match args.first() {
                    Some(Value::List(xs)) => xs.len(),
                    Some(Value::Text(s)) => unicode_scalar_len(s),
                    Some(Value::Record(m)) => m.len(),
                    Some(Value::RingHandle(id)) => self.rings.get(*id).map_or(0, RingBuf::len),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            "byte_len" => {
                let n = match args.first() {
                    Some(Value::Text(s)) => utf8_byte_len(s),
                    _ => 0,
                };
                Ok(Some(Value::Int(i64::try_from(n).unwrap_or(0))))
            }
            "is_ok" => Ok(Some(Value::Bool(!matches!(
                args.first(),
                Some(Value::Err { .. })
            )))),
            "is_err" => Ok(Some(Value::Bool(matches!(
                args.first(),
                Some(Value::Err { .. })
            )))),
            "text" => Ok(Some(Value::Text(show_value(
                args.first().unwrap_or(&Value::Void),
            )))),
            "read" => self.eval_read_builtin(args, line).map(Some),
            "read_lines" => self.eval_read_lines_builtin(args, line).map(Some),
            "read_chunks" => self.eval_read_chunks_builtin(args, line).map(Some),
            "now_ms" => Ok(Some(Value::Int(monotonic_now_ns() / 1_000_000))),
            "now_ns" => Ok(Some(Value::Int(monotonic_now_ns()))),
            "write" => self.eval_write_builtin(args, line).map(Some),
            "write_csv" => self.eval_write_csv_builtin(args, line).map(Some),
            "sleep" => {
                let ms = u64::try_from(as_i64(args.first()).max(0)).unwrap_or(0);
                self.round_sleep_ms += ms;
                Ok(Some(Value::Void))
            }
            "env" => {
                let key = show_value(args.first().unwrap_or(&Value::Void));
                let val = if self.cfg.sandbox_fs {
                    self.cfg.env_vars.get(&key).cloned()
                } else {
                    self.cfg
                        .env_vars
                        .get(&key)
                        .cloned()
                        .or_else(|| std::env::var(&key).ok())
                };
                Ok(Some(val.map_or(Value::Null, Value::Text)))
            }
            "alloc_bytes" => Ok(Some(Value::Int(
                i64::try_from(self.probe.bytes).unwrap_or(i64::MAX),
            ))),
            "matmul" => eval_matmul(args, line).map(Some),
            "crc32" => Ok(Some(eval_crc32(args))),
            _ => Ok(None),
        }
    }

    fn resolve_read_target(&self, rel: &str, line: usize) -> Result<ReadTarget, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                format!(
                    "E043: the unit test \"{tname}\" uses the file system. Mark it @integration or @e2e, or use testing.mock."
                ),
            )));
        }
        let norm = rel.strip_prefix("./").unwrap_or(rel);
        if let Some(raw) = self
            .virtual_fs
            .get(rel)
            .or_else(|| self.virtual_fs.get(norm))
            .cloned()
        {
            return Ok(ReadTarget::Virtual(raw));
        }
        let full = if self.cfg.sandbox_fs {
            match resolve_sandbox_path(&self.cfg.base_dir, rel) {
                Ok(p) => p,
                Err(msg) => {
                    return Ok(ReadTarget::IoErr(Value::Err {
                        kind: "IoError".to_owned(),
                        message: msg,
                        fields: BTreeMap::new(),
                    }));
                }
            }
        } else if Path::new(rel).is_absolute() {
            Path::new(rel).to_path_buf()
        } else {
            self.cfg.base_dir.join(rel)
        };
        if !full.is_file() {
            return Ok(ReadTarget::IoErr(Value::Err {
                kind: "IoError".to_owned(),
                message: format!("cannot read {rel}"),
                fields: BTreeMap::new(),
            }));
        }
        Ok(ReadTarget::Path(full))
    }

    fn eval_read_lines_builtin(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        match self.resolve_read_target(&rel, line)? {
            ReadTarget::Path(p) => Ok(Value::Stream(Box::new(StreamOp::FileLines {
                path: Some(p),
                virtual_content: None,
            }))),
            ReadTarget::Virtual(raw) => Ok(Value::Stream(Box::new(StreamOp::FileLines {
                path: None,
                virtual_content: Some(raw),
            }))),
            ReadTarget::IoErr(io_err) => Ok(io_err),
        }
    }

    fn eval_read_chunks_builtin(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        let req = as_i64(args.get(1));
        let chunk_bytes = usize::try_from(if req > 0 { req } else { 262_144 })
            .unwrap_or(262_144)
            .clamp(1024, 4 * 1024 * 1024);
        match self.resolve_read_target(&rel, line)? {
            ReadTarget::Path(p) => Ok(Value::Stream(Box::new(StreamOp::FileChunks {
                path: Some(p),
                virtual_content: None,
                chunk_bytes,
            }))),
            ReadTarget::Virtual(raw) => Ok(Value::Stream(Box::new(StreamOp::FileChunks {
                path: None,
                virtual_content: Some(raw),
                chunk_bytes,
            }))),
            ReadTarget::IoErr(io_err) => Ok(io_err),
        }
    }

    fn eval_read_builtin(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                format!(
                    "E043: the unit test \"{tname}\" uses the file system. Mark it @integration or @e2e, or use testing.mock."
                ),
            )));
        }
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        let norm = rel.strip_prefix("./").unwrap_or(&rel);
        if let Some(raw) = self
            .virtual_fs
            .get(&rel)
            .or_else(|| self.virtual_fs.get(norm))
            .cloned()
        {
            let ext = Path::new(&rel).extension().and_then(|s| s.to_str());
            let format = match ext {
                Some("csv") => "csv",
                Some("json") => "json",
                _ => "text",
            };
            return Ok(Value::Data {
                format: format.to_owned(),
                raw,
            });
        }
        let full = if self.cfg.sandbox_fs {
            match resolve_sandbox_path(&self.cfg.base_dir, &rel) {
                Ok(p) => p,
                Err(msg) => {
                    return Ok(Value::Err {
                        kind: "IoError".to_owned(),
                        message: msg,
                        fields: BTreeMap::new(),
                    });
                }
            }
        } else if Path::new(&rel).is_absolute() {
            Path::new(&rel).to_path_buf()
        } else {
            self.cfg.base_dir.join(&rel)
        };
        match fs::read_to_string(&full) {
            Ok(raw) => {
                let ext = Path::new(&rel).extension().and_then(|s| s.to_str());
                let format = match ext {
                    Some("csv") => "csv",
                    Some("json") => "json",
                    _ => "text",
                };
                Ok(Value::Data {
                    format: format.to_owned(),
                    raw,
                })
            }
            Err(e) => Ok(Value::Err {
                kind: "IoError".to_owned(),
                message: e.to_string(),
                fields: BTreeMap::new(),
            }),
        }
    }

    fn eval_write_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                format!(
                    "E043: the unit test \"{tname}\" uses the file system. Mark it @integration or @e2e, or use testing.mock."
                ),
            )));
        }
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        let content = show_value(args.get(1).unwrap_or(&Value::Void));
        if cfg!(target_arch = "wasm32") || !self.cfg.virtual_files.is_empty() {
            self.virtual_fs.insert(rel.clone(), content.clone());
            self.written_files.insert(rel, content);
            return Ok(Value::Void);
        }
        let full = if self.cfg.sandbox_fs {
            match resolve_sandbox_path(&self.cfg.base_dir, &rel) {
                Ok(p) => p,
                Err(msg) => {
                    return Ok(Value::Err {
                        kind: "IoError".to_owned(),
                        message: msg,
                        fields: BTreeMap::new(),
                    });
                }
            }
        } else if Path::new(&rel).is_absolute() {
            Path::new(&rel).to_path_buf()
        } else {
            self.cfg.base_dir.join(&rel)
        };
        match fs::write(&full, content) {
            Ok(()) => Ok(Value::Void),
            Err(e) => Ok(Value::Err {
                kind: "IoError".to_owned(),
                message: e.to_string(),
                fields: BTreeMap::new(),
            }),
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

    fn eval_collection_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match name {
            "upper" => Ok(Some(Value::Text(
                show_value(args.first().unwrap_or(&Value::Void)).to_uppercase(),
            ))),
            "lower" => Ok(Some(Value::Text(
                show_value(args.first().unwrap_or(&Value::Void)).to_lowercase(),
            ))),
            "first" => match args.first() {
                Some(Value::List(xs)) => Ok(Some(xs.first().cloned().unwrap_or(Value::Null))),
                Some(Value::Text(s)) => Ok(Some(
                    s.chars()
                        .next()
                        .map_or(Value::Null, |c| Value::Text(c.to_string())),
                )),
                _ => Ok(Some(Value::Null)),
            },
            "take" => {
                let n = usize::try_from(as_i64(args.get(1))).unwrap_or(0);
                match args.first().cloned() {
                    Some(Value::Stream(inner)) => {
                        Ok(Some(Value::Stream(Box::new(StreamOp::Take {
                            inner,
                            limit: n,
                        }))))
                    }
                    Some(Value::List(xs)) => {
                        Ok(Some(Value::List(xs.into_iter().take(n).collect())))
                    }
                    Some(Value::Text(s)) => Ok(Some(Value::List(
                        s.chars()
                            .take(n)
                            .map(|c| Value::Text(c.to_string()))
                            .collect(),
                    ))),
                    _ => Ok(Some(Value::List(Vec::new()))),
                }
            }
            "collect" => match args.first().cloned() {
                Some(Value::Stream(op)) => Ok(Some(Value::List(self.materialize_stream(*op)?))),
                Some(Value::Text(s)) => Ok(Some(Value::List(
                    s.chars().map(|c| Value::Text(c.to_string())).collect(),
                ))),
                Some(other) => Ok(Some(other)),
                None => Ok(Some(Value::List(Vec::new()))),
            },
            "sort" => {
                let Value::List(mut xs) = args.first().cloned().unwrap_or(Value::List(Vec::new()))
                else {
                    return Ok(Some(Value::List(Vec::new())));
                };
                if xs.first().is_some_and(|v| matches!(v, Value::Float(_))) {
                    let fs = extract_floats(args.first());
                    return Ok(Some(Value::List(
                        sort_f64(&fs).into_iter().map(Value::Float).collect(),
                    )));
                }
                xs.sort_by_key(show_value);
                Ok(Some(Value::List(xs)))
            }
            "map" => self.eval_map_builtin(args, line).map(Some),
            "filter" => self.eval_filter_builtin(args, line).map(Some),
            _ => Ok(None),
        }
    }

    fn eval_map_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let func = args.get(1).cloned().unwrap_or(Value::Null);
        match args.first().cloned() {
            Some(Value::Stream(inner)) => {
                Ok(Value::Stream(Box::new(StreamOp::Map { inner, func, line })))
            }
            Some(Value::List(xs)) => {
                let mut out = Vec::with_capacity(xs.len());
                for x in xs {
                    out.push(self.invoke_value(func.clone(), vec![x], line)?);
                }
                Ok(Value::List(out))
            }
            Some(Value::Text(s)) => {
                let mut out = Vec::new();
                for ch in s.chars() {
                    out.push(self.invoke_value(
                        func.clone(),
                        vec![Value::Text(ch.to_string())],
                        line,
                    )?);
                }
                Ok(Value::List(out))
            }
            _ => Ok(Value::List(Vec::new())),
        }
    }

    fn eval_filter_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let func = args.get(1).cloned().unwrap_or(Value::Null);
        match args.first().cloned() {
            Some(Value::Stream(inner)) => Ok(Value::Stream(Box::new(StreamOp::Filter {
                inner,
                pred: func,
                line,
            }))),
            Some(Value::List(xs)) => {
                let mut out = Vec::new();
                for x in xs {
                    if self.invoke_value(func.clone(), vec![x.clone()], line)? == Value::Bool(true)
                    {
                        out.push(x);
                    }
                }
                Ok(Value::List(out))
            }
            Some(Value::Text(s)) => {
                let mut out = Vec::new();
                for ch in s.chars() {
                    let v = Value::Text(ch.to_string());
                    if self.invoke_value(func.clone(), vec![v.clone()], line)? == Value::Bool(true)
                    {
                        out.push(v);
                    }
                }
                Ok(Value::List(out))
            }
            _ => Ok(Value::List(Vec::new())),
        }
    }

    fn eval_write_csv_builtin(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            return Err(Control::Fault(VmFault::new(
                "F007",
                line,
                "IO forbidden in @unit test",
            )));
        }
        let rows = match args.first().cloned() {
            Some(Value::Stream(op)) => self.materialize_stream(*op)?,
            Some(Value::List(xs)) => xs,
            _ => Vec::new(),
        };
        let rel = show_value(args.get(1).unwrap_or(&Value::Void));
        let full = if self.cfg.sandbox_fs {
            match resolve_sandbox_path(&self.cfg.base_dir, &rel) {
                Ok(p) => p,
                Err(msg) => {
                    return Ok(Value::Err {
                        kind: "IoError".to_owned(),
                        message: msg,
                        fields: BTreeMap::new(),
                    });
                }
            }
        } else {
            self.cfg.base_dir.join(&rel)
        };
        let mut csv_out = String::new();
        if let Some(Value::Record(first)) = rows.first() {
            let headers: Vec<String> = first.keys().cloned().collect();
            csv_out.push_str(&headers.join(","));
            csv_out.push('\n');
            for row in &rows {
                if let Value::Record(rec) = row {
                    let cols: Vec<String> = headers
                        .iter()
                        .map(|h| {
                            rec.get(h).map_or_else(String::new, |v| match v {
                                Value::Quantity(f, _) => show_value(&Value::Float(*f)),
                                other => show_value(other),
                            })
                        })
                        .collect();
                    csv_out.push_str(&cols.join(","));
                    csv_out.push('\n');
                }
            }
        }
        if cfg!(target_arch = "wasm32") || !self.cfg.virtual_files.is_empty() {
            self.virtual_fs.insert(rel.clone(), csv_out.clone());
            self.written_files.insert(rel, csv_out);
            return Ok(Value::Void);
        }
        match fs::write(&full, csv_out) {
            Ok(()) => Ok(Value::Void),
            Err(e) => Ok(Value::Err {
                kind: "IoError".to_owned(),
                message: e.to_string(),
                fields: BTreeMap::new(),
            }),
        }
    }
}

fn eval_std_pure_call(module: &str, func: &str, args: &[Value]) -> Option<Value> {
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
        ("bits", "wrap_add") => Some(Value::Int(bits::wrap_add(
            as_i64(args.first()),
            as_i64(args.get(1)),
        ))),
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

fn eval_math_builtin(name: &str, args: &[Value], line: usize) -> Result<Option<Value>, Control> {
    match name {
        "div" => {
            let q = checked_div_i64(as_i64(args.first()), as_i64(args.get(1)))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "division error")))?;
            Ok(Some(Value::Int(q)))
        }
        "abs" => match args.first() {
            Some(Value::Int(v)) => v
                .checked_abs()
                .map(|x| Some(Value::Int(x)))
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow"))),
            Some(Value::Float(f)) => Ok(Some(Value::Float(f.abs()))),
            _ => Ok(Some(Value::Int(0))),
        },
        "sqrt" => Ok(Some(Value::Float(as_f64(args.first()).sqrt()))),
        "round" => {
            let r = round_f64(as_f64(args.first()))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float")))?;
            Ok(Some(Value::Int(r)))
        }
        "floor" => {
            let r = floor_f64(as_f64(args.first()))
                .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float")))?;
            Ok(Some(Value::Int(r)))
        }
        "int" => eval_int_cast(args.first(), line).map(Some),
        "float" => match args.first() {
            #[allow(clippy::cast_precision_loss)]
            Some(Value::Int(i)) => Ok(Some(Value::Float(*i as f64))),
            Some(Value::Float(f)) => Ok(Some(Value::Float(*f))),
            _ => Ok(Some(Value::Float(0.0))),
        },
        "sum" => eval_sum(args.first(), line).map(Some),
        "mean" => {
            let fs = extract_floats(args.first());
            if fs.is_empty() {
                return Err(Control::Fault(VmFault::new(
                    "F004",
                    line,
                    "mean of empty list",
                )));
            }
            #[allow(clippy::cast_precision_loss)]
            Ok(Some(Value::Float(tree_sum_f64(&fs) / (fs.len() as f64))))
        }
        _ => Ok(None),
    }
}

fn eval_int_cast(arg: Option<&Value>, line: usize) -> Result<Value, Control> {
    match arg {
        Some(Value::Float(f)) => checked_float_to_i64(*f)
            .map(Value::Int)
            .map_err(|code| Control::Fault(VmFault::new(code, line, "invalid float"))),
        Some(Value::Int(i)) => Ok(Value::Int(*i)),
        Some(Value::Bool(b)) => Ok(Value::Int(i64::from(*b))),
        Some(Value::Text(s)) => Ok(Value::Int(s.trim().parse::<i64>().unwrap_or(0))),
        _ => Ok(Value::Int(0)),
    }
}

fn eval_sum(arg: Option<&Value>, line: usize) -> Result<Value, Control> {
    let Value::List(xs) = arg.cloned().unwrap_or(Value::List(Vec::new())) else {
        return Ok(Value::Int(0));
    };
    if xs.first().is_some_and(|v| matches!(v, Value::Float(_))) {
        let fs = extract_floats(Some(&Value::List(xs)));
        return Ok(Value::Float(tree_sum_f64(&fs)));
    }
    let mut total = 0i64;
    for v in xs {
        if let Value::Int(n) = v {
            total = total
                .checked_add(n)
                .ok_or_else(|| Control::Fault(VmFault::new("F002", line, "integer overflow")))?;
        }
    }
    Ok(Value::Int(total))
}

fn eval_matmul(args: &[Value], line: usize) -> Result<Value, Control> {
    let (Some(Value::List(a_rows)), Some(Value::List(b_rows))) = (args.first(), args.get(1)) else {
        return Err(Control::Fault(VmFault::new(
            "F009",
            line,
            "matmul expects two 2D arrays",
        )));
    };
    let mat_a = extract_matrix(a_rows, line)?;
    let mat_b = extract_matrix(b_rows, line)?;
    let rows_a = mat_a.len();
    let cols_a = mat_a.first().map_or(0, Vec::len);
    let rows_b = mat_b.len();
    let cols_b = mat_b.first().map_or(0, Vec::len);
    if cols_a != rows_b {
        return Err(Control::Fault(VmFault::new(
            "F009",
            line,
            format!("matmul shape mismatch: ({rows_a}, {cols_a}) vs ({rows_b}, {cols_b})"),
        )));
    }
    let mut out = Vec::with_capacity(rows_a);
    for row_a in &mat_a {
        let mut row_out = Vec::with_capacity(cols_b);
        for col in 0..cols_b {
            let sum: f64 = row_a
                .iter()
                .zip(&mat_b)
                .map(|(&va, row_b)| va * row_b[col])
                .sum();
            row_out.push(Value::Float(sum));
        }
        out.push(Value::List(row_out));
    }
    Ok(Value::List(out))
}

fn extract_matrix(rows: &[Value], line: usize) -> Result<Vec<Vec<f64>>, Control> {
    let mut mat = Vec::with_capacity(rows.len());
    for r in rows {
        let Value::List(cols) = r else {
            return Err(Control::Fault(VmFault::new(
                "F009",
                line,
                "expected 2D matrix",
            )));
        };
        let mut row = Vec::with_capacity(cols.len());
        for c in cols {
            row.push(as_f64(Some(c)));
        }
        mat.push(row);
    }
    Ok(mat)
}

fn eval_crc32(args: &[Value]) -> Value {
    let mut crc = u32::try_from(as_u64(args.first())).unwrap_or(0) ^ 0xFFFF_FFFF;
    let limit = usize::try_from(as_u64(args.get(2))).unwrap_or(usize::MAX);
    if let Some(Value::List(bytes)) = args.get(1) {
        for v in bytes.iter().take(limit) {
            let b = u8::try_from(as_u64(Some(v)) & 0xFF).unwrap_or(0);
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
    }
    Value::Int(i64::from(crc ^ 0xFFFF_FFFF))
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

fn resolve_sandbox_path(base_dir: &Path, rel: &str) -> Result<std::path::PathBuf, String> {
    use std::path::Component;
    let rel_path = Path::new(rel);
    if rel.is_empty() || rel_path.is_absolute() {
        return Err("path escapes sandbox".to_owned());
    }
    for comp in rel_path.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err("path escapes sandbox".to_owned());
        }
    }
    let canon_base = fs::canonicalize(base_dir).map_err(|_| "sandbox root invalid".to_owned())?;
    let candidate = canon_base.join(rel_path);
    if let Ok(meta) = fs::symlink_metadata(&candidate)
        && meta.file_type().is_symlink()
    {
        return Err("symlink access denied in sandbox".to_owned());
    }
    if candidate.exists() {
        let canon = fs::canonicalize(&candidate).map_err(|_| "path escapes sandbox".to_owned())?;
        if !canon.starts_with(&canon_base) {
            return Err("path escapes sandbox".to_owned());
        }
        return Ok(canon);
    }
    if let Some(parent) = candidate.parent()
        && parent.exists()
    {
        let canon_parent =
            fs::canonicalize(parent).map_err(|_| "path escapes sandbox".to_owned())?;
        if !canon_parent.starts_with(&canon_base) {
            return Err("path escapes sandbox".to_owned());
        }
    }
    Ok(candidate)
}

enum ReadTarget {
    Path(std::path::PathBuf),
    Virtual(String),
    IoErr(Value),
}

fn monotonic_now_ns() -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        use std::time::Instant;
        static START: OnceLock<Instant> = OnceLock::new();
        let elapsed = START.get_or_init(Instant::now).elapsed().as_nanos();
        i64::try_from(elapsed).unwrap_or(i64::MAX)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

fn read_process_rss_bytes(fallback_peak: u64) -> i64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(statm) = fs::read_to_string("/proc/self/statm")
            && let Some(res_pages) = statm
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u64>().ok())
        {
            return i64::try_from(res_pages.saturating_mul(4096)).unwrap_or(i64::MAX);
        }
    }
    i64::try_from(fallback_peak).unwrap_or(i64::MAX)
}
