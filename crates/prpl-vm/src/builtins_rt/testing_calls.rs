//! Test runtime support for temporary directories, snapshots, and subprocess fixtures.
use crate::eval::{Control, HttpMockEntry, Vm, VmConfig, as_i64, run_program};
use crate::value::{Value, VmFault, show_value};
use indexmap::IndexMap;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

impl Vm<'_> {
    pub(super) fn eval_std_testing_call(
        &mut self,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match func {
            "mock" => {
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
            "mock_down" => {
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
            "tempdir" => self.eval_testing_tempdir(line).map(Some),
            "snapshot" => self.eval_testing_snapshot(args, line).map(Some),
            "run" => self.eval_testing_run(args, line).map(Some),
            _ => Ok(None),
        }
    }

    fn eval_testing_tempdir(&mut self, line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::unit_temp(tname),
            )));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let vdir = format!("prpl-virtual-{}", self.temp_dirs.len());
            self.temp_dirs.push(std::path::PathBuf::from(&vdir));
            return Ok(Value::Text(vdir));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Ok(dir) = tempfile::tempdir() else {
                return Ok(Value::Err {
                    kind: "IoError".to_owned(),
                    message: prpl_diag::native::CANNOT_CREATE_TEMP_DIRECTORY.to_owned(),
                    fields: BTreeMap::new(),
                });
            };
            let path = dir.path().display().to_string();
            self.temp_dirs.push(dir);
            Ok(Value::Text(path))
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
                        prpl_diag::code::F001,
                        line,
                        prpl_diag::runtime::snapshot_missing(&key),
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
                    prpl_diag::code::F001,
                    line,
                    prpl_diag::runtime::snapshot_changed(&key, &diff),
                )))
            }
        }
    }

    fn eval_testing_run(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.test_tier != "e2e" {
            let tname = self.cfg.test_name.as_deref().unwrap_or("test");
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::e2e_required(tname),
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
        fs::read_to_string(target).map_err(|e| {
            Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::test_process(&e),
            ))
        })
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
