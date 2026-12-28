//! Run every generated family for the exact proposed compiler before review.
use prpl_test_support::engine_parity::{FAMILIES, compare};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

// The review script scans declarations independently. Also require the parser
// to see exactly the recorded test templates, including inline tests.
#[test]
fn inventory_matches_parsed_declarations() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut recorded = BTreeMap::<String, Vec<String>>::new();
    let ledger = std::fs::read_to_string(root.join("tests/language/test_inventory.csv")).unwrap();
    for row in prpl_stdlib::pure_modules::csv::parse_csv(&ledger) {
        let names = recorded.entry(row["source"].clone()).or_default();
        if !names.contains(&row["template"]) {
            names.push(row["template"].clone());
        }
    }
    assert!(!recorded.is_empty());
    if !root.join(".git").exists() {
        for (file, expected) in &recorded {
            let path = root.join(file);
            if path.is_file() {
                let source = std::fs::read_to_string(path).unwrap();
                assert_eq!(&parsed_tests(&source, file), expected, "{file}");
            }
        }
        return;
    }
    let files = Command::new("git")
        .args([
            "ls-files",
            "-co",
            "--exclude-standard",
            "-z",
            "--",
            "*.prpl",
        ])
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(files.status.success(), "{files:?}");
    for file in std::str::from_utf8(&files.stdout)
        .unwrap()
        .split_terminator('\0')
    {
        let path = root.join(file);
        if !path.is_file() || file.starts_with("site/examples/") || file.starts_with("assets/prpl/")
        {
            continue;
        }
        let source = std::fs::read_to_string(path).unwrap();
        let expected = recorded.remove(file).unwrap_or_default();
        assert_eq!(parsed_tests(&source, file), expected, "{file}");
    }
    assert!(
        recorded.is_empty(),
        "Missing sources: {:?}",
        recorded.keys()
    );
}

fn parsed_tests(source: &str, file: &str) -> Vec<String> {
    use prpl_syntax::ast::Item;
    let parsed = prpl_syntax::parse(source, file);
    parsed
        .program
        .items
        .iter()
        .filter_map(|item| {
            let entry = if let Item::Export { item, .. } = item {
                item.as_ref()
            } else {
                item
            };
            match entry {
                Item::TestDecl(test) => Some(test.name.clone()),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn generated_effects_match_the_vm_and_compiled_programs() {
    let path = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    let cli = PathBuf::from(path).canonicalize().unwrap();
    let mut jobs = Vec::new();
    for family in 0..FAMILIES {
        for [a, b, op] in [[7, 0, 0], [4, 2, 1], [9, 1, 2], [0, 6, 3]] {
            let seed = [family, a, b, op];
            for optimize in [false, true] {
                jobs.push((seed, optimize));
            }
        }
    }
    let results = prpl_test_support::case_pool::collect(jobs.len(), |idx| {
        let (seed, optimize) = jobs[idx];
        std::panic::catch_unwind(|| compare(&cli, &seed, optimize))
            .err()
            .map(|_| (seed, optimize))
    });
    let failures = results.into_iter().flatten().collect::<Vec<_>>();
    assert!(
        failures.is_empty(),
        "Reproduce the following seeds and optimization flags: {failures:?}"
    );
}
