//! Read the runtime case inventory shared by native and JIT checks.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Read a case directive without interpreting text inside a program.
pub fn header(source: &str, key: &str) -> Option<String> {
    let prefix = format!("// {key}:");
    source.lines().find_map(|line| {
        line.trim()
            .strip_prefix(&prefix)
            .map(|value| value.trim().to_owned())
    })
}

fn collect(dir: &Path, cases: &mut BTreeSet<PathBuf>) {
    for entry in fs::read_dir(dir).expect("language case directory") {
        let path = entry.expect("case path").path();
        if path.is_dir() {
            collect(&path, cases);
        } else if path.extension().is_some_and(|ext| ext == "prpl") {
            let source = fs::read_to_string(&path).expect("language fixture");
            if source.starts_with("// covers:")
                && header(&source, "command").is_none_or(|cmd| cmd == "run")
                && header(&source, "expect-error").is_none()
            {
                cases.insert(path);
            }
        }
    }
}

/// Require exact runtime source identities before running any backend comparisons.
pub fn runtime_cases(root: &Path) -> Vec<(PathBuf, String)> {
    let manifest = fs::read_to_string(root.join("inventory.csv")).expect("case inventory");
    let mut expected = BTreeSet::new();
    for row in manifest.lines().skip(1) {
        if let Some(file) = row.strip_suffix(",run,runtime") {
            assert!(expected.insert(root.join(file)), "duplicate case {file}");
        }
    }
    let mut cases = BTreeSet::new();
    collect(&root.join("cases"), &mut cases);
    collect(&root.join("pkgs"), &mut cases);
    assert!(!expected.is_empty());
    assert_eq!(cases, expected, "runtime inventory drift");
    cases
        .into_iter()
        .map(|path| {
            let source = fs::read_to_string(&path).expect("read language case");
            (path, source)
        })
        .collect()
}

#[test]
fn inventory_retains_only_runnable_positive_sources() {
    let ws = crate::TempWorkspace::new("inventory");
    let source = "// covers: sample\n// command: run\nprint(7)";
    let path = ws.write_prpl("cases/nested/a.prpl", source);
    ws.write_file(
        "inventory.csv",
        "file,command,tier\ncases/nested/a.prpl,run,runtime\n",
    );
    ws.write_file("cases/data.txt", source);
    ws.write_prpl("pkgs/b.prpl", "// covers: check\n// command: check");
    ws.write_prpl("pkgs/c.prpl", "// covers: failure\n// expect-error: E001");
    ws.write_prpl("pkgs/helper.prpl", "print(1)");
    assert_eq!(header(source, "command").as_deref(), Some("run"));
    assert_eq!(runtime_cases(ws.path()), vec![(path, source.to_owned())]);
}
