//! Test runtime support for temporary directories, snapshots, and subprocess fixtures.
use crate::eval::{Control, HttpMockEntry, Vm, VmConfig, as_i64, run_program};
use crate::value::{Value, VmFault, show_value};
use indexmap::IndexMap;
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
                    fields: std::collections::BTreeMap::new(),
                });
            };
            let path = dir.path().display().to_string();
            self.temp_dirs.push(dir);
            Ok(Value::Text(path))
        }
    }

    fn eval_testing_snapshot(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        self.snap_count += 1;
        let label = args.get(1).map(show_value);
        let got = args.first().map(show_value).unwrap_or_default();
        crate::snapshots::observe(
            self.cfg,
            &self.virtual_fs,
            &mut self.snapshot_writes,
            self.snap_count,
            label.as_deref(),
            got,
        )
        .map(|()| Value::Void)
        .map_err(|message| Control::Fault(VmFault::new(prpl_diag::code::F001, line, message)))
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
            statement_coverage: self.cfg.statement_coverage
                && target.parent().and_then(|p| p.canonicalize().ok())
                    == self.cfg.base_dir.canonicalize().ok(),
            base_dir: target
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf(),
            cli_args,
            env_vars,
            source_file: Some(target.clone()),
            max_steps: self.cfg.max_steps,
            test_deadline: self.cfg.test_deadline,
            mutated_files: self.cfg.mutated_files.clone(),
            ..VmConfig::default()
        };
        let result = if let Some(host) = self.cfg.test_program
            && self.cfg.mutated_files.is_empty()
        {
            host(&target, child_cfg)
        } else {
            self.run_test_source(&rel, &target, &child_cfg, line)?
        };
        let out = match result {
            Ok(out) => out,
            Err(error) => {
                let mut rec = IndexMap::new();
                rec.insert("exit".to_owned(), Value::Int(3));
                rec.insert("stdout".to_owned(), Value::Text(String::new()));
                rec.insert("stderr".to_owned(), Value::Text(error));
                return Ok(Value::Record(rec));
            }
        };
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

    fn run_test_source(
        &self,
        rel: &str,
        target: &Path,
        cfg: &VmConfig,
        line: usize,
    ) -> Result<Result<crate::eval::VmOutcome, String>, Control> {
        let file_base = target.file_name().and_then(|n| n.to_str()).unwrap_or(rel);
        let src = self.load_testing_run_source(rel, target, file_base, line)?;
        let file = target.display().to_string();
        let mut parsed = prpl_syntax::parse(&src, &file);
        if let Some(error) = parsed.diags.first() {
            return Ok(Err(error.to_string()));
        }
        if cfg.statement_coverage {
            prpl_syntax::coverage::instrument(
                &mut parsed.program,
                prpl_syntax::origins::Sources::single(&file),
            );
        }
        Ok(Ok(run_program(&parsed.program, cfg)))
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
