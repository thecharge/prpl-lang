//! Build the program requested by a native end-to-end test. Arguments and
//! environment overrides are data for the finished program, never compiler
//! flags or build settings.
use super::{
    apply_manifest_c11_hardening, compile_run_binary, configure_run_child_env, emit_run_module,
    load_dir_cluster_and_compliance, policy, resolve_effective_level,
};
use prpl_diag::Diagnostic;
use prpl_syntax::origins::Sources;
use std::path::{Path, PathBuf};
use std::process::Command;

// Each end-to-end trial owns at most one temporary executable. Check the
// package and regenerate C for every request so changes to the fixture,
// its dependencies or its permissions remain visible within the trial.
#[derive(Default)]
pub(crate) struct TrialBuild {
    image: Option<Image>,
}

struct Image {
    source: String,
    executable: PathBuf,
    _directory: tempfile::TempDir,
}

impl TrialBuild {
    fn command(&mut self, source: String) -> Result<Command, String> {
        if let Some(image) = &self.image
            && image.source == source
        {
            return Ok(Command::new(&image.executable));
        }
        let (executable, directory) = compile_run_binary(&source)?;
        let command = Command::new(&executable);
        self.image = Some(Image {
            source,
            executable,
            _directory: directory,
        });
        Ok(command)
    }
}

pub(crate) fn build(
    trial: &mut TrialBuild,
    path: &Path,
    backend: &str,
    trace: bool,
) -> Result<Command, String> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let flags = ["--mem-engine".to_owned(), backend.to_owned()];
    let (mut program, memory, origins) = prepare(path, dir, &flags, trace)?;
    let checked = prpl_check::check_program(&program, &path.display().to_string());
    instrument(&mut program, path, origins.as_ref());
    let mut pir = prpl_pir::lower_program(&program, &checked);
    policy::bind_memory(&mut pir, memory, path, &flags);
    let mut messages = Vec::new();
    let (cluster, _) = load_dir_cluster_and_compliance(dir, &mut messages);
    let mut src = if trace {
        prpl_backend_c11::emit_val::emit_sync_val_module(&pir, None)?
    } else {
        emit_run_module(pir, false)?
    };
    if trace {
        src.insert_str(0, "#define PRPL_TEST_COVERAGE 1\n");
    }
    let src = apply_manifest_c11_hardening(src, dir, &flags, false);
    let mut cmd = trial.command(src)?;
    cmd.current_dir(dir);
    configure_run_child_env(&mut cmd, &flags, &cluster, dir);
    Ok(cmd)
}

type Prepared = (
    prpl_syntax::Program,
    prpl_vm::eval::MemoryPlan,
    Option<prpl_syntax::origins::Origins>,
);

fn prepare(path: &Path, dir: &Path, flags: &[String], trace: bool) -> Result<Prepared, String> {
    let level = resolve_effective_level(flags, dir);
    let mut package =
        crate::package_check::check_package(path, level, false).map_err(diagnostics)?;
    let origins = trace.then(|| std::mem::take(&mut package.origins));
    let (program, memory) = package.into_vm().map_err(diagnostics)?;
    Ok((program, memory, origins))
}

fn instrument(
    program: &mut prpl_syntax::Program,
    path: &Path,
    origins: Option<&prpl_syntax::origins::Origins>,
) {
    if let Some(origins) = origins {
        prpl_syntax::coverage::instrument(
            program,
            Sources {
                entry: &path.display().to_string(),
                origins: Some(origins),
            },
        );
    }
}

pub(crate) fn run_vm(
    path: &Path,
    mut cfg: prpl_vm::VmConfig,
) -> Result<prpl_vm::VmOutcome, String> {
    let backend = cfg.env_vars[prpl_constants::env::MEMORY_BACKEND].clone();
    let flags = ["--mem-engine".to_owned(), backend];
    let (mut program, mut memory, origins) =
        prepare(path, &cfg.base_dir, &flags, cfg.statement_coverage)?;
    instrument(&mut program, path, origins.as_ref());
    super::apply_vm_engine(&mut memory, &flags);
    cfg.memory = Some(memory);
    let (cluster, _) = load_dir_cluster_and_compliance(&cfg.base_dir, &mut Vec::new());
    cfg.global_mem_budget = cluster
        .memory
        .budget
        .as_deref()
        .and_then(super::parse_budget_bytes);
    Ok(prpl_vm::eval::run_bundle(program, &cfg))
}

fn diagnostics(errors: Vec<Diagnostic>) -> String {
    errors
        .into_iter()
        .map(|d| d.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::{TrialBuild, build};
    use prpl_test_support::{ManifestBuilder, TempWorkspace};
    use std::fs;

    #[test]
    fn reuse_is_local_to_a_trial_and_rechecks_source_and_permissions() {
        let project = TempWorkspace::new("trial");
        let policy = |access: &str| {
            ManifestBuilder::new("shop", "1.0.0")
                .level(2)
                .raw_section(&format!("[capabilities]\nenv = true\nfs = \"{access}\"\n"))
        };
        project.write_manifest(&policy("read"));
        let entry = project.write_prpl(
            "main.prpl",
            "assert(is_ok(read(`pkg.toml`)))\nprint(env(`NAME`) or `missing`)\n",
        );
        let mut trial = TrialBuild::default();
        let mut first = build(&mut trial, &entry, "tree", false).unwrap();
        let mut second = build(&mut trial, &entry, "tree", false).unwrap();
        assert_eq!(first.get_program(), second.get_program());
        assert_eq!(first.env("NAME", "Ada").output().unwrap().stdout, b"Ada\n");
        assert_eq!(second.env("NAME", "Eve").output().unwrap().stdout, b"Eve\n");

        project.write_manifest(&policy("none"));
        let err = build(&mut trial, &entry, "tree", false).unwrap_err();
        assert!(err.contains("E015"), "{err}");
        fs::write(&entry, "print(42)\n").unwrap();
        let mut changed = build(&mut trial, &entry, "tree", false).unwrap();
        assert_ne!(first.get_program(), changed.get_program());
        assert_eq!(changed.output().unwrap().stdout, b"42\n");
        assert!(!std::path::Path::new(first.get_program()).exists());
        drop(trial);
        assert!(!std::path::Path::new(changed.get_program()).exists());
    }
}
