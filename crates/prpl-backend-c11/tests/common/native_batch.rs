//! Compile identical generated support code once per suite and sanitizer configuration.
//! A fresh process still runs each original entry point, with no selector in its arguments.
use super::parallel::run_parallel;
use prpl_backend_c11::test_bundle::groups;
use prpl_backend_c11::{BuildOptions, compile_c11_with_options};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone)]
pub(super) struct Target {
    path: PathBuf,
    index: Option<usize>,
}

impl Target {
    pub(super) fn command(&self) -> Command {
        let mut cmd = Command::new(&self.path);
        if let Some(index) = self.index {
            cmd.arg(index.to_string());
        }
        cmd
    }
}

pub(super) fn build(
    label: &str,
    sources: &[String],
    dir: &Path,
    options: &BuildOptions,
) -> Vec<Target> {
    assert!(!sources.is_empty(), "empty suite {label}");
    let groups = groups(sources);
    let path = |index| dir.join(format!("{label}_{index}"));
    run_parallel(groups.len(), |index| {
        let group = &groups[index];
        compile_c11_with_options(&group.source, &path(index), options)
            .unwrap_or_else(|e| panic!("{label} cases {:?} compile: {e}", group.cases));
    });
    let mut targets = vec![None; sources.len()];
    for (index, group) in groups.iter().enumerate() {
        for &case in &group.cases {
            let target = Target {
                path: path(index),
                index: (group.cases.len() > 1).then_some(case),
            };
            assert!(targets[case].replace(target).is_none());
        }
    }
    eprintln!(
        "{label}    {} cases    {} native builds",
        sources.len(),
        groups.len()
    );
    targets
        .into_iter()
        .map(|target| target.expect("missing case"))
        .collect()
}

#[test]
fn shared_entries_preserve_arguments_failure_and_process_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let src = [
        "static int state;\nint main(void) {\nreturn ++state == 1 ? 0 : 1;\n}\n",
        "static int state;\nint main(int _c_argc, char **_c_argv) {\nreturn _c_argc == 1 && !_c_argv[1] && !state ? 17 : 1;\n}\n",
        "int different;\nint main(void) {\nreturn 19;\n}\n",
    ].map(str::to_owned);
    let targets = build("isolation", &src, dir.path(), &BuildOptions::default());
    assert_eq!(targets[0].path, targets[1].path);
    assert_ne!(targets[0].path, targets[2].path);
    for (i, code) in [(0, 0), (1, 17), (2, 19), (0, 0)] {
        assert_eq!(
            super::common::run_cmd_retry(&mut targets[i].command())
                .status
                .code(),
            Some(code)
        );
    }
    let mut unknown = Command::new(&targets[0].path);
    assert_eq!(
        super::common::run_cmd_retry(unknown.arg("99"))
            .status
            .code(),
        Some(125)
    );
}
