//! File I/O and sandbox path resolution built-ins (`read`, `read_lines`, `read_chunks`, `write`, `write_csv`).

use crate::eval::{Control, Vm, as_i64};
use crate::value::{StreamOp, Value, VmFault, show_value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub(super) enum ReadTarget {
    Path(PathBuf),
    Virtual(String),
    IoErr(Value),
}

impl Vm<'_> {
    pub(super) fn eval_host_builtin(
        &mut self,
        name: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match name {
            "open" | "create" => self.file_handle(name, args, line).map(Some),
            "close" => {
                if let [Value::FileHandle(id)] = args {
                    self.files.remove(id);
                }
                Ok(Some(Value::Void))
            }
            "read_line" if !args.is_empty() => self.read_handle(args, line).map(Some),
            "read_line" => self
                .read_stdin_line(line, |input| std::io::stdin().read_line(input))
                .map(Some),
            "read" => self.eval_read_builtin(args, line).map(Some),
            "read_lines" => self.eval_read_lines_builtin(args, line).map(Some),
            "read_chunks" => self.eval_read_chunks_builtin(args, line).map(Some),
            "write" => self.eval_write_builtin(args, line).map(Some),
            "write_csv" | "write_psv" | "write_tsv" | "write_json" | "write_jsonl" => self
                .eval_write_formatted_builtin(args, name.trim_start_matches("write_"), line)
                .map(Some),
            _ => Ok(self.process_builtin(name, args)),
        }
    }

    fn process_builtin(&mut self, name: &str, args: &[Value]) -> Option<Value> {
        match name {
            "now" => Some(Value::Int(
                self.cfg.clock_ns.unwrap_or(super::monotonic_now_ns)() / 1_000_000_000,
            )),
            "now_ms" => Some(Value::Int(
                self.cfg.clock_ns.unwrap_or(super::monotonic_now_ns)() / 1_000_000,
            )),
            "now_ns" => Some(Value::Int(self
                .cfg
                .clock_ns
                .unwrap_or(super::monotonic_now_ns)(
            ))),
            "sleep" => {
                let ms = u64::try_from(as_i64(args.first()).max(0)).unwrap_or(0);
                self.round_sleep_ms = self.round_sleep_ms.saturating_add(ms);
                Some(Value::Void)
            }
            "env" => {
                let key = show_value(args.first().unwrap_or(&Value::Void));
                let val = match self.env_overrides.get(&key) {
                    Some(v) => v.clone(),
                    None => self.cfg.environment(&key),
                };
                Some(val.map_or(Value::Null, Value::Text))
            }
            _ => None,
        }
    }

    pub(crate) fn read_stdin_line(
        &mut self,
        line: usize,
        read: impl FnOnce(&mut String) -> std::io::Result<usize>,
    ) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let name = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::unit_stdin(name),
            )));
        }
        if let Some(lines) = &self.cfg.stdin_lines {
            let Some(line) = lines.get(self.stdin_cursor) else {
                return Ok(io_error(prpl_diag::native::CANNOT_READ_FILE));
            };
            self.stdin_cursor += 1;
            return Ok(Value::Text(line.clone()));
        }
        let mut input = String::new();
        if self.cfg.sandbox_fs || cfg!(target_arch = "wasm32") {
            return Ok(io_error(prpl_diag::native::CANNOT_READ_FILE));
        }
        match read(&mut input) {
            Ok(0) | Err(_) => Ok(io_error(prpl_diag::native::CANNOT_READ_FILE)),
            Ok(_) => Ok(Value::Text(input.trim_end_matches(['\r', '\n']).to_owned())),
        }
    }

    fn file_handle(&mut self, name: &str, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::UNIT_IO,
            )));
        }
        let [Value::Text(path) | Value::JsonText(path)] = args else {
            return Ok(io_error(prpl_diag::native::MISSING_FILE_PATH));
        };
        let file = if name == "create" {
            if self.cfg.uses_virtual_files() {
                self.virtual_fs.insert(path.clone(), String::new());
                self.written_files.insert(path.clone(), String::new());
                None
            } else {
                let target = match self.write_target(path) {
                    Ok(target) => target,
                    Err(message) => return Ok(io_error(message)),
                };
                Some(fs::File::create(target))
            }
        } else {
            match self.resolve_read_target(path, line)? {
                ReadTarget::IoErr(error) => return Ok(error),
                ReadTarget::Virtual(raw) => {
                    return Ok(self
                        .register_handle(Some(Box::new(std::io::Cursor::new(raw.into_bytes())))));
                }
                ReadTarget::Path(target) => Some(fs::File::open(target)),
            }
        };
        let Ok(file) = file.transpose() else {
            return Ok(io_error(if name == "create" {
                prpl_diag::native::CANNOT_WRITE_FILE
            } else {
                prpl_diag::native::CANNOT_READ_FILE
            }));
        };
        Ok(self
            .register_handle(file.map(|input| Box::new(std::io::BufReader::new(input)) as Box<_>)))
    }

    fn read_handle(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        use std::io::{BufRead, Read};
        let [Value::FileHandle(id)] = args else {
            return Ok(io_error(prpl_diag::native::CANNOT_READ_FILE));
        };
        let available = self.boundaries.iter().fold(
            self.cfg
                .global_mem_budget
                .unwrap_or(u64::MAX)
                .saturating_sub(self.live_bytes),
            |n, b| n.min(b.limit_bytes.saturating_sub(b.used_bytes)),
        );
        let Some(reader) = self.files.get_mut(id) else {
            return Ok(io_error(prpl_diag::native::CANNOT_READ_FILE));
        };
        let mut text = String::new();
        let size = reader
            .take(available.saturating_add(1))
            .read_line(&mut text);
        if matches!(size, Ok(0) | Err(_)) || text.contains('\0') {
            return Ok(io_error(prpl_diag::native::CANNOT_READ_FILE));
        }
        self.charge_alloc(text.len() as u64, line)?;
        text.truncate(text.trim_end_matches(['\r', '\n']).len());
        Ok(Value::Text(text))
    }

    fn register_handle(&mut self, file: Option<Box<dyn std::io::BufRead + Send + Sync>>) -> Value {
        let id = self.next_handle;
        let Some(next) = id.checked_add(1) else {
            return io_error(prpl_diag::native::OUT_OF_MEMORY);
        };
        self.next_handle = next;
        if let Some(file) = file {
            self.files.insert(id, file);
        }
        Value::FileHandle(id)
    }

    pub(super) fn write_target(&self, path: &str) -> Result<PathBuf, String> {
        if self.cfg.sandbox_fs {
            resolve_sandbox_path(&self.cfg.base_dir, path)
        } else {
            Ok(self.cfg.base_dir.join(path))
        }
    }

    pub(super) fn resolve_read_target(
        &self,
        rel: &str,
        line: usize,
    ) -> Result<ReadTarget, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::unit_filesystem(tname),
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
        if self.cfg.uses_virtual_files() {
            return Ok(ReadTarget::IoErr(io_error(
                prpl_diag::runtime::cannot_read(rel),
            )));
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
                message: prpl_diag::runtime::cannot_read(rel),
                fields: BTreeMap::new(),
            }));
        }
        Ok(ReadTarget::Path(full))
    }

    fn slice_line_shard(raw: &str, shard: usize, total: usize) -> String {
        // An unsigned shard is also out of range when the total is zero.
        if shard >= total {
            return String::new();
        }
        let bytes = raw.as_bytes();
        let boundary = |part: usize| {
            let offset = (bytes.len() as u128 * part as u128) / total as u128;
            let mut start = usize::try_from(offset).unwrap_or(bytes.len());
            while start > 0 && start < bytes.len() && bytes[start - 1] != b'\n' {
                start += 1;
            }
            start
        };
        raw[boundary(shard)..boundary(shard + 1)].to_owned()
    }

    pub(super) fn eval_read_lines_builtin(
        &self,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        if rel == "-" {
            if self.cfg.forbid_io {
                let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
                return Err(Control::Fault(VmFault::new(
                    prpl_diag::code::F007,
                    line,
                    prpl_diag::runtime::unit_stdin(tname),
                )));
            }
            return Ok(Value::Stream(Box::new(StreamOp::FileLines {
                path: Some(PathBuf::from("-")),
                virtual_content: None,
            })));
        }
        let shard_spec = if args.len() >= 3 {
            Some((
                usize::try_from(as_i64(args.get(1))).unwrap_or(usize::MAX),
                usize::try_from(as_i64(args.get(2))).unwrap_or(0),
            ))
        } else {
            None
        };
        match self.resolve_read_target(&rel, line)? {
            ReadTarget::Path(p) => {
                if let Some((shard, total)) = shard_spec {
                    let Ok(raw) = std::fs::read_to_string(&p) else {
                        return Ok(io_error(prpl_diag::runtime::cannot_read(&rel)));
                    };
                    return Ok(Value::Stream(Box::new(StreamOp::FileLines {
                        path: None,
                        virtual_content: Some(Self::slice_line_shard(&raw, shard, total)),
                    })));
                }
                Ok(Value::Stream(Box::new(StreamOp::FileLines {
                    path: Some(p),
                    virtual_content: None,
                })))
            }
            ReadTarget::Virtual(raw) => {
                let content = shard_spec
                    .map(|(shard, total)| Self::slice_line_shard(&raw, shard, total))
                    .unwrap_or(raw);
                Ok(Value::Stream(Box::new(StreamOp::FileLines {
                    path: None,
                    virtual_content: Some(content),
                })))
            }
            ReadTarget::IoErr(io_err) => Ok(io_err),
        }
    }

    pub(super) fn eval_read_chunks_builtin(
        &self,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        let req = as_i64(args.get(1));
        let chunk_bytes = usize::try_from(if req > 0 { req } else { 262_144 })
            .unwrap_or(262_144)
            .clamp(1024, prpl_constants::memory::MAX_RECORD_BYTES);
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

    pub(super) fn eval_read_builtin(&self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::unit_filesystem(tname),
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
            let format = ext.unwrap_or("text");
            return Ok(Value::Data {
                format: format.to_owned(),
                raw,
            });
        }
        if self.cfg.uses_virtual_files() {
            return Ok(io_error(prpl_diag::runtime::cannot_read(&rel)));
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
                let format = ext.unwrap_or("text");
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

    pub(super) fn eval_write_builtin(
        &mut self,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::unit_filesystem(tname),
            )));
        }
        let rel = show_value(args.first().unwrap_or(&Value::Void));
        if let Some(error @ Value::Err { .. }) = args.get(1) {
            return Ok(error.clone());
        }
        if matches!(args, [_, _, Value::Text(mode) | Value::JsonText(mode)] if mode == prpl_constants::ATOMIC_LINES)
        {
            return self.write_lines(&rel, &args[1], line);
        }
        Ok(self.write_text(rel, args))
    }

    fn write_text(&mut self, rel: String, args: &[Value]) -> Value {
        let content = show_value(args.get(1).unwrap_or(&Value::Void));
        let remove = matches!(args, [_, Value::Text(value) | Value::JsonText(value), Value::Text(mode) | Value::JsonText(mode)] if value.is_empty() && mode == prpl_constants::REMOVE_WRITE);
        if args.len() > 2
            && !remove
            && !matches!(args, [_, _, Value::Text(mode) | Value::JsonText(mode)] if mode == prpl_constants::ATOMIC_WRITE)
        {
            return io_error(prpl_diag::native::INVALID_WRITE_MODE);
        }
        if self.cfg.uses_virtual_files() {
            if remove {
                self.virtual_fs.remove(&rel);
                self.written_files.remove(&rel);
            } else {
                self.virtual_fs.insert(rel.clone(), content.clone());
                self.written_files.insert(rel, content);
            }
            return Value::Void;
        }
        let full = match self.write_target(&rel) {
            Ok(full) => full,
            Err(message) => return io_error(message),
        };
        let result = if args.len() > 2 {
            super::durable::durable_replace(&full, (!remove).then_some(content.as_str()))
        } else {
            fs::write(&full, content)
        };
        result.map_or_else(|e| io_error(e.to_string()), |()| Value::Void)
    }

    pub(super) fn eval_write_formatted_builtin(
        &mut self,
        args: &[Value],
        format: &str,
        line: usize,
    ) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::UNIT_IO,
            )));
        }
        let Some(path @ (Value::Text(_) | Value::JsonText(_))) = args.get(1) else {
            return Ok(io_error(prpl_diag::native::MISSING_FILE_PATH));
        };
        let payload = match args.first().cloned() {
            Some(Value::Stream(op)) => Value::List(self.materialize_stream(*op)?),
            Some(other) => other,
            None => Value::List(Vec::new()),
        };
        let normalized = normalize_quantities(payload);
        let encoded = super::pure_calls::eval_data_call(
            "format",
            &[normalized, Value::Text(format.to_owned())],
        );
        if matches!(encoded, Value::Err { .. }) {
            return Ok(encoded);
        }
        self.eval_write_builtin(&[path.clone(), encoded], line)
    }
}

fn normalize_quantities(val: Value) -> Value {
    match val {
        Value::Quantity(amount, _) => Value::Float(amount),
        Value::List(xs) => Value::List(xs.into_iter().map(normalize_quantities).collect()),
        Value::Record(mut fields) => {
            for v in fields.values_mut() {
                let taken = std::mem::replace(v, Value::Null);
                *v = normalize_quantities(taken);
            }
            Value::Record(fields)
        }
        other => other,
    }
}

pub(super) fn io_error(message: impl Into<String>) -> Value {
    Value::Err {
        kind: "IoError".into(),
        message: message.into(),
        fields: BTreeMap::new(),
    }
}

fn resolve_sandbox_path(base_dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel_path = Path::new(rel);
    if rel.is_empty() || rel_path.is_absolute() {
        return Err(prpl_diag::error_text!(sandbox_escape).to_owned());
    }
    for comp in rel_path.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(prpl_diag::error_text!(sandbox_escape).to_owned());
        }
    }
    let canon_base = fs::canonicalize(base_dir)
        .map_err(|_| prpl_diag::error_text!(invalid_sandbox_root).to_owned())?;
    let candidate = canon_base.join(rel_path);
    if let Ok(meta) = fs::symlink_metadata(&candidate)
        && meta.file_type().is_symlink()
    {
        return Err(prpl_diag::error_text!(sandbox_symlink).to_owned());
    }
    if candidate.exists() {
        let canon = fs::canonicalize(&candidate)
            .map_err(|_| prpl_diag::error_text!(sandbox_escape).to_owned())?;
        if !canon.starts_with(&canon_base) {
            return Err(prpl_diag::error_text!(sandbox_escape).to_owned());
        }
        return Ok(canon);
    }
    if let Some(parent) = candidate.parent()
        && parent.exists()
    {
        let canon_parent = fs::canonicalize(parent)
            .map_err(|_| prpl_diag::error_text!(sandbox_escape).to_owned())?;
        if !canon_parent.starts_with(&canon_base) {
            return Err(prpl_diag::error_text!(sandbox_escape).to_owned());
        }
    }
    Ok(candidate)
}

#[cfg(all(test, unix))]
#[test]
fn sandbox_rejects_symlink_escapes_for_reads_and_new_files() {
    use std::os::unix::fs::symlink;
    let ws = prpl_test_support::TempWorkspace::new("sandbox");
    let file = ws.write_file("app/local.txt", "local");
    let outside = ws.write_file("private/data.txt", "private");
    let root = ws.path().join("app");
    symlink(outside.parent().unwrap(), root.join("escape")).unwrap();
    symlink(&outside, root.join("link")).unwrap();
    for path in [
        "",
        "../private/data.txt",
        "link",
        "escape/data.txt",
        "escape/new.txt",
    ] {
        assert!(resolve_sandbox_path(&root, path).is_err(), "{path}");
    }
    assert!(resolve_sandbox_path(&root, outside.to_str().unwrap()).is_err());
    assert_eq!(
        resolve_sandbox_path(&root, "local.txt").unwrap(),
        file.canonicalize().unwrap()
    );
    assert_eq!(
        resolve_sandbox_path(&root, "new.txt").unwrap(),
        root.canonicalize().unwrap().join("new.txt")
    );
}
