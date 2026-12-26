//! Execute the catalog examples against the selected compiler.
#[path = "support/builtin_guide.rs"]
mod builtin_guide;
#[path = "support/builtin_mutations.rs"]
mod builtin_mutations;
#[path = "support/embedded_catalog.rs"]
mod embedded_catalog;
#[path = "support/guide.rs"]
mod guide;
#[path = "support/registry_guide.rs"]
mod registry_guide;
use prpl_config::lessons::{BUILTIN_REFERENCE, builtin_example};
use prpl_stdlib::BUILTINS;
use prpl_syntax::{AstVisitor, ast::Expr, parse, walk_expr, walk_program};
use prpl_test_support::{TempWorkspace, conformance::header};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const CASES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/language/builtins");

#[derive(Default)]
struct Calls(BTreeSet<String>);

impl AstVisitor for Calls {
    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Call { callee, .. } = expr
            && let Expr::Ident { name, .. } = callee.as_ref()
        {
            self.0.insert(name.clone());
        }
        walk_expr(self, expr);
    }
}

fn inventory(dir: &Path) -> Vec<(String, String)> {
    let mut names = BTreeSet::new();
    let mut examples = vec![];
    for builtin in BUILTINS {
        let name = builtin.name;
        let file = format!("{name}.prpl");
        assert!(names.insert(file.clone()), "duplicate {name}");
        assert!(!dir.join(&file).is_symlink());
        let source = fs::read_to_string(dir.join(&file)).expect("catalog fixture");
        assert!(
            prpl_syntax::is_canonical(&source),
            "{file} needs formatting"
        );
        assert!(!source.lines().any(|line| line.starts_with("// skip")));
        let bad = header(&source, "reject").expect("missing rejection example");
        let invalid = parse(&bad, &file);
        assert!(invalid.diags.is_empty());
        let mut bad_calls = Calls::default();
        walk_program(&mut bad_calls, &invalid.program);
        assert!(bad_calls.0.contains(name));
        let proof = matches!(name, "any" | "assume");
        assert_eq!(
            header(&source, "command").as_deref(),
            proof.then_some("prove")
        );
        let parsed = parse(&source, &file);
        assert!(parsed.diags.is_empty(), "{file}: {:?}", parsed.diags);
        let mut calls = Calls::default();
        walk_program(&mut calls, &parsed.program);
        assert!(calls.0.contains(name), "{file} does not call {name}");
        assert!(
            header(&source, "expect").is_some(),
            "{file} lacks an expected result"
        );
        examples.push((file, source));
    }
    let actual: BTreeSet<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, actual);
    examples
}

fn execute(
    cli: &Path,
    file: &str,
    source: &str,
    args: &[&str],
    rejection: bool,
) -> Result<String, String> {
    let work = TempWorkspace::new("builtin");
    let mut cmd = Command::new(cli);
    work.write_prpl(file, source);
    if let Some(input) = header(source, "input") {
        work.write_file("input.txt", &input);
    }
    if let Some(setting) = header(source, "environment") {
        let (key, value) = setting.split_once('=').unwrap();
        assert_eq!(key, "PRPL_EXAMPLE");
        cmd.env(key, value);
    }
    let cache = work.path().join("cache");
    fs::create_dir(&cache).unwrap();
    let mut child = cmd
        .current_dir(work.path())
        .args(args)
        .args(["--level", "3", file])
        .env(prpl_constants::env::NO_CACHE, "1")
        .env(prpl_constants::CACHE_DIR_ENV, &cache)
        .env("TMPDIR", work.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(line) = header(source, "stdin") {
        writeln!(child.stdin.take().unwrap(), "{line}").unwrap();
    }
    let result = child.wait_with_output().unwrap();
    assert!(fs::read_dir(cache).unwrap().next().is_none());
    compare(&work, source, args, rejection, result)
}

fn compare(
    work: &TempWorkspace,
    source: &str,
    args: &[&str],
    rejection: bool,
    result: std::process::Output,
) -> Result<String, String> {
    if rejection {
        if result.status.code() != Some(3)
            || !String::from_utf8_lossy(&result.stderr).contains("E005")
        {
            return Err(format!("expected E005 for {source}: {result:?}"));
        }
        return Ok(String::new());
    }
    if !result.status.success() {
        return Err(format!("{result:?}"));
    }
    if args[0] == "check" {
        return Ok(String::new());
    }
    if args[0] == "run" && header(source, "command").is_some() {
        assert!(result.stdout.is_empty() && result.stderr.is_empty());
        return Ok(String::new());
    }
    let expected = source
        .lines()
        .filter_map(|s| s.strip_prefix("// expect: "))
        .collect::<Vec<_>>()
        .join("\n");
    let out = String::from_utf8(result.stdout).unwrap();
    if out != format!("{expected}\n") || !result.stderr.is_empty() {
        return Err(format!(
            "expected {expected:?}, got {out:?}, stderr {:?}",
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    if let Some(path) = header(source, "output-file") {
        assert_eq!(Path::new(&path).file_name().unwrap(), path.as_str());
        let expected: String = serde_json::from_str(&header(source, "contents").unwrap()).unwrap();
        let data = fs::read_to_string(work.path().join(path)).map_err(|e| e.to_string())?;
        if expected != data {
            return Err(format!("expected {expected:?}, got {data:?}"));
        }
    }
    Ok(out)
}

fn compiler_digest(cli: &Path) -> String {
    let mut digest = Sha256::new();
    std::io::copy(&mut fs::File::open(cli).unwrap(), &mut digest).unwrap();
    format!("{:x}", digest.finalize())
}

// Each fixture owns its files and cache. Merge in catalog order, regardless of completion order.
fn catalog_map<T: Sync, R: Send + Sync>(items: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let count = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(4);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<_> = items.iter().map(|_| std::sync::OnceLock::new()).collect();
    std::thread::scope(|scope| {
        for _ in 0..count.min(items.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    assert!(results[i].set(run(item)).is_ok());
                }
            });
        }
    });
    results
        .into_iter()
        .map(|cell| cell.into_inner().unwrap())
        .collect()
}

fn run_builtin(
    cli: &Path,
    file: &str,
    source: &str,
    builtin: &prpl_stdlib::BuiltinSpec,
) -> (String, Vec<String>) {
    let mut failed = Vec::new();
    let mut output = String::new();
    let commands: &[&[&str]] = if header(source, "command").as_deref() == Some("prove") {
        &[
            &["check"],
            &["run", "--vm"],
            &["run"],
            &["run", "--tree-shake", "--optimize"],
            &["prove"],
        ]
    } else {
        &[
            &["check"],
            &["run", "--vm"],
            &["run"],
            &["run", "--tree-shake", "--optimize"],
        ]
    };
    let bad = header(source, "reject").unwrap();
    for args in commands {
        if let Err(message) = execute(cli, file, &bad, args, true) {
            failed.push(format!("{file} {args:?}: {message:.250}"));
        }
        match execute(cli, file, source, args, false) {
            Ok(out) => output = out,
            Err(message) => failed.push(format!("{file} {args:?}: {message:.250}")),
        }
    }
    let lesson = header(source, "lesson").unwrap();
    let recipe = source
        .lines()
        .filter(|s| !s.starts_with("// expect:") && !s.starts_with("// lesson:"))
        .collect::<Vec<_>>()
        .join("\n");
    let example = builtin_example(builtin.name, builtin.signature, &lesson, &recipe, &output);
    (example, failed)
}

#[test]
fn executable_builtin_catalog() {
    let cli = std::path::PathBuf::from(
        std::env::var_os(prpl_constants::env::BIN)
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into()),
    );
    assert!(!cli.is_symlink());
    let digest = compiler_digest(&cli);
    if let Ok(expected) = std::env::var(prpl_constants::env::COMPILER_SHA256) {
        assert_eq!(expected, digest);
    }
    let mut examples = String::new();
    let mut failed = vec![];
    let cases: Vec<_> = inventory(Path::new(CASES))
        .into_iter()
        .zip(BUILTINS)
        .collect();
    assert_eq!(cases.len(), BUILTINS.len());
    for (example, errors) in catalog_map(&cases, |((file, source), builtin)| {
        run_builtin(&cli, file, source, builtin)
    }) {
        examples.push_str(&example);
        failed.extend(errors);
    }
    let mut modules = module_examples(&cli);
    modules.push_str(&registry_guide::reference(&cli));
    modules.push_str(&clock_reference(&cli));
    let allocation = include_str!("../../../tests/language/builtins/alloc_bytes.prpl");
    let grammar = include_str!("../../../tests/grammar/PRPL-Syntax.md");
    let recipe = allocation
        .lines()
        .filter(|line| !line.starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(grammar.contains(&recipe));
    assert_eq!(compiler_digest(&cli), digest);
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    guide::write_or_verify_doc(
        BUILTIN_REFERENCE,
        &builtin_guide::reference(&examples, &modules),
    );
}

#[test]
fn catalog_rejects_missing_extra_skipped_and_renamed_programs() {
    let workspace = TempWorkspace::new("builtin-inventory");
    let dir = workspace.path();
    let expected = inventory(Path::new(CASES));
    for (name, source) in &expected {
        workspace.write_prpl(name, source);
    }
    let reject = || assert!(std::panic::catch_unwind(|| inventory(dir)).is_err());
    let (file, source) = &expected[0];
    let path = dir.join(file);
    fs::remove_file(&path).unwrap();
    reject();
    workspace.write_prpl("extra.prpl", source);
    reject();
    workspace.write_prpl(file, source);
    reject();
    fs::remove_file(dir.join("extra.prpl")).unwrap();
    workspace.write_prpl(file, &format!("// skip: disabled\n{source}"));
    reject();
    workspace.write_prpl(file, "// print(42)\nlet value = 42\n// expect: 42\n");
    reject();
    workspace.write_prpl(file, source);
    assert_eq!(inventory(dir), expected);
}

fn clock_reference(cli: &Path) -> String {
    let source = include_str!("../../../tests/language/clock_sample.prpl");
    assert!(prpl_syntax::is_canonical(source));
    let mut output = String::new();
    for flags in [
        &["run", "--vm"][..],
        &["run"][..],
        &["run", "--tree-shake", "--optimize"][..],
    ] {
        output = execute(cli, "clock_sample.prpl", source, flags, false).unwrap();
    }
    let recipe = source
        .lines()
        .filter(|line| !line.starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "\n{}",
        prpl_config::lessons::clock_reference(&recipe, &output)
    )
}

fn module_examples(cli: &Path) -> String {
    let dir = Path::new(CASES).parent().unwrap().join("modules");
    let modules = [
        "array",
        "bits",
        "buf",
        "bytes",
        "crypto",
        "csv",
        "decimal",
        "encoding",
        "fft",
        "frame",
        "html",
        "integrate",
        "interpolate",
        "iso",
        "json",
        "linalg",
        "map",
        "math",
        "ndimage",
        "once",
        "optimize",
        "plot",
        "pool",
        "queue",
        "regex",
        "set",
        "signal",
        "sparse",
        "spatial",
        "stats",
        "text",
        "time",
    ];
    assert_eq!(fs::read_dir(&dir).unwrap().count(), modules.len());
    catalog_map(&modules, |&module| {
        let file = format!("{module}.prpl");
        let source = fs::read_to_string(dir.join(&file)).unwrap();
        assert!(prpl_syntax::is_canonical(&source));
        let mut output = String::new();
        for args in [
            &["check"][..],
            &["run", "--vm"],
            &["run"],
            &["run", "--tree-shake", "--optimize"],
        ] {
            output = execute(cli, &file, &source, args, false)
                .unwrap_or_else(|e| panic!("{file} {args:?}: {e}"));
        }
        let recipe = source
            .lines()
            .filter(|line| !line.starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        prpl_config::lessons::module_example(
            module,
            &header(&source, "lesson").unwrap(),
            &recipe,
            &output,
        )
    })
    .concat()
}
