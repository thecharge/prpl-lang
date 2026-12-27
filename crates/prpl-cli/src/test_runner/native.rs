//! Native tests can share generated support code within a suite and memory policy.
//! Each trial has a fresh process, bounded duration and isolated output.
use crate::commands_build::apply_manifest_c11_hardening;
use crate::commands_core::compile_run_binary;
use prpl_constants::env;
use prpl_diag::cli_message;
use prpl_syntax::ast::{Item, Program};
use prpl_test::runner::{Case, CaseExecutor, TestRunConfig, TestTier, Trial, test_tier};
use prpl_vm::VmConfig;
use std::collections::BTreeMap;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

type Binary = (PathBuf, tempfile::TempDir);
type Selection = Result<(usize, Option<usize>), String>;

#[derive(Default)]
pub(super) struct Executor {
    binaries: Vec<Result<Binary, String>>,
    entries: BTreeMap<String, BTreeMap<String, Selection>>,
}

impl Executor {
    fn build(&mut self, cases: &[&Case], cfg: &TestRunConfig, engine: &str) {
        let mut sources = Vec::new();
        let mut names = Vec::new();
        let entries = self.entries.entry(engine.to_owned()).or_default();
        for case in cases {
            match emit(case, cfg, engine) {
                Ok(source) => {
                    sources.push(source);
                    names.push(case.test.name.clone());
                }
                Err(message) => {
                    entries.insert(case.test.name.clone(), Err(message));
                }
            }
        }
        self.compile_groups(&sources, &names, engine, &mut compile_run_binary);
    }

    fn compile_groups(
        &mut self,
        sources: &[String],
        names: &[String],
        engine: &str,
        compile: &mut dyn FnMut(&str) -> Result<Binary, String>,
    ) {
        let entries = self.entries.entry(engine.to_owned()).or_default();
        for group in prpl_backend_c11::test_bundle::groups(sources) {
            let binary = compile(&group.source);
            if binary.is_err() && group.cases.len() > 1 {
                // A failed translation unit cannot establish which individual case failed.
                for idx in group.cases {
                    let slot = self.binaries.len();
                    self.binaries.push(
                        compile(&sources[idx]).map_err(|error| normalize_compile_error(&error)),
                    );
                    entries.insert(names[idx].clone(), Ok((slot, None)));
                }
                continue;
            }
            let slot = self.binaries.len();
            self.binaries
                .push(binary.map_err(|error| normalize_compile_error(&error)));
            for &idx in &group.cases {
                let selector = (group.cases.len() > 1).then_some(idx);
                entries.insert(names[idx].clone(), Ok((slot, selector)));
            }
        }
    }
}

impl CaseExecutor for Executor {
    fn prepare(&mut self, cases: &[&Case], cfg: &TestRunConfig) {
        self.entries.clear();
        self.binaries.clear();
        for engine in prpl_constants::memory::TEST_BACKENDS {
            self.build(cases, cfg, engine);
        }
    }

    fn execute(&mut self, case: &Case, cfg: &VmConfig, _: usize) -> Trial {
        let engine = &cfg.env_vars[env::MEMORY_BACKEND];
        let Some(entry) = self
            .entries
            .get(engine)
            .and_then(|map| map.get(&case.test.name))
        else {
            return Trial::failed(format!(cli_message!(test_worker), engine));
        };
        let (slot, selector) = match entry {
            Ok(selection) => *selection,
            Err(error) => return Trial::failed(error.clone()),
        };
        let (exe, _) = match &self.binaries[slot] {
            Ok(binary) => binary,
            Err(error) => return Trial::failed(error.clone()),
        };
        start(exe, cfg, selector)
            .unwrap_or_else(|error| Trial::failed(format!(cli_message!(test_worker), error)))
    }
}

fn emit(case: &Case, cfg: &TestRunConfig, engine: &str) -> Result<String, String> {
    let forbid_io = test_tier(&case.test.decorators) == TestTier::Unit;
    let mut items = case.declarations.as_ref().clone();
    items.push(Item::TestDecl(case.test.clone()));
    let mut program = Program { items };
    let checked = prpl_check::check_program(&program, &case.file.display().to_string());
    if let Some(error) = checked
        .diags
        .iter()
        .find(|d| d.severity == prpl_diag::Severity::Error)
    {
        return Err(error.to_string());
    }
    program.items = case.executable().to_vec();
    program.items.push(Item::TestDecl(case.prepared().clone()));
    if forbid_io {
        prpl_check::test_tiers::guard_unit(&mut program, &checked, &case.test.name);
    }
    let pir = prpl_pir::lower_program(&program, &checked);
    let mut source = prpl_backend_c11::emit_c11(&pir, Some(0))?;
    source.insert_str(0, "#define PRPL_TEST_WITNESS 1\n");
    if cfg.tracing() {
        source.insert_str(0, "#define PRPL_TEST_COVERAGE 1\n");
    }
    if forbid_io {
        source.insert_str(0, "#define PRPL_UNIT_TEST 1\n");
    }
    let flags = ["--mem-engine".to_owned(), engine.to_owned()];
    let source = apply_manifest_c11_hardening(source, &cfg.base_dir, &flags, false);
    Ok(source)
}

fn normalize_compile_error(err: &str) -> String {
    err.lines()
        .map(|line| {
            if let Some((before, path)) = line.split_once("/prpl_c11_")
                && let Some((_, rest)) = path.split_once("/unit.prpl.c")
            {
                return format!("{before}/prpl_c11_<build>/unit.prpl.c{rest}");
            }
            if let Some((before, path)) = line.split_once("/o/")
                && let Some((_, rest)) = path.split_once("/unit.prpl.o")
            {
                return format!("{before}/o/<cache>/unit.prpl.o{rest}");
            }
            if let Some(pos) = line.find("/zig/o/")
                && let Some(rel) = line[pos + 7..].find('/')
            {
                let prefix = &line[..pos + 7];
                let rest = &line[pos + 7 + rel..];
                return format!("{prefix}<cache>{rest}");
            }
            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn trial_command(exe: &Path, cfg: &VmConfig) -> Command {
    let mut command = Command::new(exe);
    command.current_dir(&cfg.base_dir).envs(&cfg.env_vars);
    if cfg.test_inputs.is_empty() {
        command.env_remove(env::TEST_INPUTS);
    } else {
        command.env(
            env::TEST_INPUTS,
            prpl_vm::eval::PropertyInputs::encode(&cfg.test_inputs),
        );
    }
    if let Some(name) = &cfg.test_name {
        command.env(env::TEST_NAME, name);
    }
    command
}

fn start(exe: &Path, cfg: &VmConfig, selector: Option<usize>) -> io::Result<Trial> {
    let mut command = trial_command(exe, cfg);
    if let Some(idx) = selector {
        command.arg(idx.to_string());
    }
    let mut channel = super::snapshots::Channel::open(&mut command)?;
    let mut observed = Trial::default();
    let mut stdout = tempfile::tempfile()?;
    let mut stderr = tempfile::tempfile()?;
    command
        .stdin(Stdio::piped())
        .stdout(stdout.try_clone()?)
        .stderr(stderr.try_clone()?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn()?;
    wait(
        &mut child,
        &mut channel,
        cfg,
        &mut observed,
        &mut stdout,
        &mut stderr,
    )?;
    observed.execution = Some(("c11", channel.backend()?));
    Ok(observed)
}

fn wait(
    child: &mut Child,
    channel: &mut super::snapshots::Channel,
    cfg: &VmConfig,
    observed: &mut Trial,
    stdout: &mut std::fs::File,
    stderr: &mut std::fs::File,
) -> io::Result<()> {
    let limit = cfg.test_deadline.map_or(30_000, |(_, ms)| ms);
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            channel.fault(observed)?;
            finish(observed, status, stdout, stderr)?;
            return channel.coverage(observed);
        }
        if let Err(error) = channel.poll(child, cfg, observed, start, Duration::from_millis(limit))
            && error.kind() != io::ErrorKind::TimedOut
        {
            terminate(child)?;
            return Err(error);
        }
        if start.elapsed() >= Duration::from_millis(limit) {
            terminate(child)?;
            let code = prpl_diag::code::F006;
            let mut trial =
                Trial::failed(format!("{code}: {}", prpl_diag::testing::timeout(limit)));
            trial.fault_code = Some(code.to_owned());
            *observed = trial;
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn finish(
    observed: &mut Trial,
    status: std::process::ExitStatus,
    stdout: &mut std::fs::File,
    stderr: &mut std::fs::File,
) -> io::Result<()> {
    stdout.rewind()?;
    stderr.rewind()?;
    stdout.read_to_string(&mut observed.stdout)?;
    stderr.read_to_string(&mut observed.stderr)?;
    // A snapshot rejection already has its detailed message.
    if !status.success() && observed.error.is_none() {
        let message = observed.stderr.trim();
        observed.error = Some(if message.is_empty() {
            format!(cli_message!(test_exit), status)
        } else {
            message.to_owned()
        });
    }
    Ok(())
}

pub(super) fn terminate(child: &mut Child) -> io::Result<()> {
    // The test may have started an e2e child. Signal only our private group,
    // before waiting, while the child's identifier cannot be recycled.
    #[cfg(unix)]
    let _ = Command::new("/bin/kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .status();
    #[cfg(windows)]
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &child.id().to_string()])
        .status();
    let _ = child.kill();
    child.wait().map(|_| ())
}

#[cfg(test)]
mod tests;
