//! File I/O and sandbox path resolution built-ins (`read`, `read_lines`, `read_chunks`, `write`, `write_csv`).

use crate::eval::{Control, Vm, as_i64};
use crate::value::{StreamOp, Value, VmFault, show_value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

enum ReadTarget {
    Path(PathBuf),
    Virtual(String),
    IoErr(Value),
}

impl Vm<'_> {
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
                    "F007",
                    line,
                    format!(
                        "E043: the unit test \"{tname}\" uses stdin. Mark it @integration or @e2e."
                    ),
                )));
            }
            return Ok(Value::Stream(Box::new(StreamOp::FileLines {
                path: Some(PathBuf::from("-")),
                virtual_content: None,
            })));
        }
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

    pub(super) fn eval_read_chunks_builtin(
        &self,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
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

    pub(super) fn eval_read_builtin(&self, args: &[Value], line: usize) -> Result<Value, Control> {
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

    pub(super) fn eval_write_builtin(
        &mut self,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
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

    pub(super) fn eval_write_csv_builtin(
        &mut self,
        args: &[Value],
        line: usize,
    ) -> Result<Value, Control> {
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

fn resolve_sandbox_path(base_dir: &Path, rel: &str) -> Result<PathBuf, String> {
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
