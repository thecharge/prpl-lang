//! Deterministic E2E documentation generator (`Task 5.7`):
//! emits `README.md`, `docs/language/`, `docs/internals/`, `docs/kb.json`,
//! and `man/prpl.1` atomically only when all tests pass, enforcing `E037`–`E039`
//! and ASD-STE100 ≤20-word sentences (`S-KB-1`..`S-KB-8`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, Item, Program, StrPart, TestDecl};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// One verified `@doc("...")` recipe extracted from a passing E2E test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocEntry {
    /// Target doc slug (e.g. `00-readme/01-functions`, `language/01-basics`, `internals/01-pir`).
    pub target: String,
    /// Verified test name.
    pub test_name: String,
    /// Leading `///` prose lines.
    pub prose: Vec<String>,
    /// Exact PRPL recipe source code.
    pub recipe: String,
    /// Captured deterministic stdout.
    pub stdout: String,
    /// 12-hex SHA-256 fingerprint of `recipe + stdout`.
    pub fingerprint: String,
}

/// Knowledge-base record written to `docs/kb.json` for LSP hover & search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KbEntry {
    /// Stable entry ID (`target`).
    pub id: String,
    /// Display title.
    pub title: String,
    /// Plain-English summary (≤20-word STE sentences).
    pub summary: String,
    /// Verified PRPL code snippet.
    pub code: String,
    /// Verified output.
    pub output: String,
    /// Content fingerprint.
    pub fingerprint: String,
}

/// Complete deterministic bundle produced by `generate_docs_from_source`.
#[derive(Debug, Clone, Default)]
pub struct DocBundle {
    /// Relative output path -> deterministic file contents.
    pub files: BTreeMap<PathBuf, String>,
    /// Verified entries in deterministic order.
    pub entries: Vec<DocEntry>,
}

/// Result of `prpl doc --check` drift verification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DriftReport {
    /// Relative paths whose on-disk content differs by ≥1 byte (or is missing).
    pub out_of_date: Vec<PathBuf>,
}

impl DriftReport {
    /// True when every generated file matches disk byte-for-byte.
    pub fn is_clean(&self) -> bool {
        self.out_of_date.is_empty()
    }
}

/// Validate `E037`–`E039`, run every doc test, and render all outputs in memory.
///
/// Guarantees **atomic zero-write-on-failure**: this function NEVER writes to disk;
/// callers must inspect `Ok(bundle)` before calling [`write_doc_bundle`].
pub fn generate_docs_from_source(
    file: &str,
    src: &str,
    work_dir: &Path,
    readme_only: bool,
) -> Result<DocBundle, Vec<Diagnostic>> {
    let parsed = parse(src, file);
    if !parsed.diags.is_empty() {
        return Err(parsed.diags);
    }

    let (decls, tests) = split_items(&parsed.program);
    let mut diags = Vec::new();
    let mut seen_targets = BTreeSet::new();
    let mut entries = Vec::new();

    for t in &tests {
        let Some(target) = extract_doc_target(t) else {
            continue;
        };
        validate_doc_entry(file, t, &target, &mut seen_targets, &mut diags);
        if !diags.is_empty() {
            continue;
        }
        let stdout = execute_doc_test(file, &decls, t, work_dir)?;
        let recipe = build_standalone_recipe(src, &decls, t);
        let fp = doc_fingerprint(&recipe, &stdout);
        entries.push(DocEntry {
            target,
            test_name: t.name.clone(),
            prose: t.doc.clone(),
            recipe,
            stdout,
            fingerprint: fp,
        });
    }

    if !diags.is_empty() {
        return Err(diags);
    }

    let mut files = BTreeMap::new();
    let readme_entries: Vec<&DocEntry> = entries
        .iter()
        .filter(|e| e.target.starts_with("00-readme/") || e.target == "README.md")
        .collect();
    if !readme_entries.is_empty() {
        files.insert(PathBuf::from("README.md"), render_readme(&readme_entries));
    }

    if !readme_only {
        render_books_kb_and_man(&entries, &mut files);
    }

    Ok(DocBundle { files, entries })
}

/// Write a verified [`DocBundle`] to `root_dir`.
pub fn write_doc_bundle(bundle: &DocBundle, root_dir: &Path) -> Result<(), String> {
    for (rel, content) in &bundle.files {
        let full = root_dir.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        fs::write(&full, content).map_err(|e| format!("{}: {e}", full.display()))?;
    }
    Ok(())
}

/// Byte-for-byte drift check rejecting even a 1-byte difference (`prpl doc --check`).
pub fn check_doc_drift(bundle: &DocBundle, root_dir: &Path) -> DriftReport {
    let mut out_of_date = Vec::new();
    for (rel, expected) in &bundle.files {
        let full = root_dir.join(rel);
        match fs::read_to_string(&full) {
            Ok(existing) if existing == *expected => {}
            _ => out_of_date.push(rel.clone()),
        }
    }
    DriftReport { out_of_date }
}

fn split_items(program: &Program) -> (Vec<Item>, Vec<TestDecl>) {
    let mut decls = Vec::new();
    let mut tests = Vec::new();
    for item in &program.items {
        match item {
            Item::TestDecl(t) => tests.push(t.clone()),
            other => decls.push(other.clone()),
        }
    }
    (decls, tests)
}

fn extract_doc_target(t: &TestDecl) -> Option<String> {
    for d in &t.decorators {
        if d.name == "doc"
            && let Some(Expr::Str { parts, .. }) = d.args.first()
        {
            let mut s = String::new();
            for p in parts {
                if let StrPart::Literal(lit) = p {
                    s.push_str(lit);
                }
            }
            return Some(s);
        }
    }
    None
}

fn validate_doc_entry(
    file: &str,
    t: &TestDecl,
    target: &str,
    seen: &mut BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    if t.doc.is_empty() || t.doc.iter().all(|l| l.trim().is_empty()) {
        diags.push(Diagnostic::error(
            "E037",
            file,
            t.line,
            format!("@doc test '{}' is missing /// prose", t.name),
            "Every @doc test must have plain-English /// documentation above it.",
            "Add one or more /// lines above the @doc decorator.",
        ));
    }
    if target.is_empty()
        || target.contains("..")
        || target.starts_with('/')
        || !seen.insert(target.to_owned())
    {
        diags.push(Diagnostic::error(
            "E039",
            file,
            t.line,
            format!("invalid or duplicate @doc target '{target}'"),
            "Each @doc target must be a unique relative slug inside the workspace.",
            "Choose a unique relative @doc path without '..'.",
        ));
    }
    let mut in_fence = false;
    for line in &t.doc {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || trimmed.starts_with('#') || trimmed.starts_with('|') || trimmed.is_empty() {
            continue;
        }
        for sentence in trimmed.split(['.', '!', '?']) {
            let words = sentence.split_whitespace().count();
            if words > 20 {
                diags.push(Diagnostic::error(
                    "E038",
                    file,
                    t.line,
                    format!("/// sentence has {words} words (limit is 20)"),
                    "PRPL documentation follows ASD-STE100 plain-English rules.",
                    "Split the sentence into shorter sentences of at most 20 words.",
                ));
            }
        }
    }
}

fn execute_doc_test(
    file: &str,
    decls: &[Item],
    t: &TestDecl,
    work_dir: &Path,
) -> Result<String, Vec<Diagnostic>> {
    let mut items = decls.to_vec();
    for stmt in &t.body.stmts {
        items.push(Item::Stmt(stmt.clone()));
    }
    let prog = Program { items };
    let out = run_program(
        &prog,
        &VmConfig {
            base_dir: work_dir.to_path_buf(),
            ..VmConfig::default()
        },
    );
    if out.exit_code != 0 {
        let detail = out.fault.map_or_else(
            || {
                out.exit_message
                    .unwrap_or_else(|| format!("exit code {}", out.exit_code))
            },
            |f| format!("{}: {}", f.code, f.message),
        );
        return Err(vec![Diagnostic::error(
            "E037",
            file,
            t.line,
            format!("doc test '{}' failed: {detail}", t.name),
            "Documentation is generated only when every E2E doc test passes.",
            "Fix the failing test before regenerating docs.",
        )]);
    }
    Ok(out.stdout)
}

fn build_standalone_recipe(src: &str, decls: &[Item], t: &TestDecl) -> String {
    let test_src = src.get(t.span.start..t.span.end).unwrap_or("").trim();
    let lines: Vec<&str> = src.lines().collect();
    let decl_slices: Vec<(String, String)> = decls
        .iter()
        .filter_map(|item| extract_decl_name_and_source(item, &lines))
        .collect();

    let mut needed_idents = collect_ident_tokens(test_src);
    let mut selected = vec![false; decl_slices.len()];
    loop {
        let mut changed = false;
        for (idx, (name, text)) in decl_slices.iter().enumerate() {
            if !selected[idx] && needed_idents.contains(name.as_str()) {
                selected[idx] = true;
                needed_idents.extend(collect_ident_tokens(text));
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut parts: Vec<&str> = decl_slices
        .iter()
        .enumerate()
        .filter_map(|(idx, (_, text))| selected[idx].then_some(text.as_str()))
        .collect();
    parts.push(test_src);
    parts.join("\n\n")
}

fn extract_decl_name_and_source(item: &Item, lines: &[&str]) -> Option<(String, String)> {
    match item {
        Item::Use { path, line } => {
            let alias = path.rsplit('/').next()?.to_owned();
            let slice = slice_lines(lines, *line, *line)?;
            Some((alias, slice))
        }
        Item::FnDecl(f) => {
            let start = f.decorators.first().map_or(f.line, |d| d.line.min(f.line));
            let slice = slice_lines(lines, start, f.end_line)?;
            Some((f.name.clone(), slice))
        }
        Item::TypeDecl(td) => {
            let start = td
                .decorators
                .first()
                .map_or(td.line, |d| d.line.min(td.line));
            let end = find_balanced_end_line(lines, td.line);
            let slice = slice_lines(lines, start, end)?;
            Some((td.name.clone(), slice))
        }
        Item::EnumDecl(ed) => {
            let start = ed
                .decorators
                .first()
                .map_or(ed.line, |d| d.line.min(ed.line));
            let end = find_balanced_end_line(lines, ed.line);
            let slice = slice_lines(lines, start, end)?;
            Some((ed.name.clone(), slice))
        }
        _ => None,
    }
}

fn slice_lines(lines: &[&str], start_1based: usize, end_1based: usize) -> Option<String> {
    if start_1based == 0 || end_1based < start_1based || start_1based > lines.len() {
        return None;
    }
    let end = end_1based.min(lines.len());
    Some(lines[start_1based - 1..end].join("\n").trim().to_owned())
}

fn find_balanced_end_line(lines: &[&str], start_1based: usize) -> usize {
    let mut depth = 0i32;
    let mut saw_brace = false;
    for (idx, line) in lines
        .iter()
        .enumerate()
        .skip(start_1based.saturating_sub(1))
    {
        for ch in line.chars() {
            if ch == '{' {
                depth += 1;
                saw_brace = true;
            } else if ch == '}' {
                depth -= 1;
            }
        }
        if !saw_brace || depth <= 0 {
            return idx + 1;
        }
    }
    lines.len()
}

fn collect_ident_tokens(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut cur = String::new();
    for ch in src.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            out.insert(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.insert(cur);
    }
    out
}

/// Compute deterministic 12-hex SHA-256 fingerprint for a recipe + stdout pair.
pub fn doc_fingerprint(recipe: &str, stdout: &str) -> String {
    let mut h = Sha256::new();
    h.update(recipe.as_bytes());
    h.update(b"\n---\n");
    h.update(stdout.as_bytes());
    let hex = format!("{:x}", h.finalize());
    hex.chars().take(12).collect()
}

fn render_readme(entries: &[&DocEntry]) -> String {
    let mut out = String::new();
    out.push_str("# PRPL Language (`1.0.0-alpha.3`)\n\n");
    out.push_str("> **PRPL** — Intuition follows form. Form follows function.\n\n");
    out.push_str("## What Is PRPL?\n\n");
    out.push_str(
        "PRPL is a compiled programming language that reads like Python and runs like C.\n",
    );
    out.push_str(
        "It has no garbage collector, no hidden pauses, and strict compile-time safety.\n",
    );
    out.push_str(
        "You can build CLI tools, streaming data pipelines, web apps, and embedded firmware.\n",
    );
    out.push_str("Every example below comes from a passing end-to-end test.\n\n");
    out.push_str("```mermaid\nflowchart LR\n");
    out.push_str("    SRC[\"PRPL Source\"] --> CHK[\"Type + Safety + Spell Checks\"]\n");
    out.push_str("    CHK --> PIR[\"PIR + Unison CAS Cache\"]\n");
    out.push_str("    PIR --> NAT[\"Native C11 / LLVM / SIMD\"]\n");
    out.push_str("    PIR --> WASM[\"WASM + Browser IDE\"]\n");
    out.push_str("    PIR --> SMT[\"Z3 Formal Proofs\"]\n");
    out.push_str("```\n\n");
    out.push_str("## Try PRPL Now\n\n");
    out.push_str("- **Browser IDE (zero install)**: Open the [PRPL Browser IDE](https://thecharge.github.io/prpl-lang/ide/) or run `./scripts/dev_pages.sh`.\n");
    out.push_str("- **Interactive 1 GB Benchmark & OTel Explorer**: View [live 14 MB streaming results](https://thecharge.github.io/prpl-lang/benchmarks.html).\n");
    out.push_str("- **Language Book & Guides**: Read the [PRPL Language Book](docs/language/index.md) and [20 runnable examples](examples/README.md).\n\n");
    out.push_str("## Install and Hello World\n\n");
    out.push_str("Install PRPL on Linux or macOS without Rust, Python, or system Z3:\n\n");
    out.push_str("```bash\n");
    out.push_str("# Quick install script (or use Homebrew, APT, WinGet, or Docker)\n");
    out.push_str("./scripts/install.sh\n\n");
    out.push_str("# Or run in a clean rootless container\n");
    out.push_str("docker build -f packaging/Dockerfile.toolchain -t prpl-toolchain .\n\n");
    out.push_str("# Create and run your first program\n");
    out.push_str("prpl init hello\n");
    out.push_str("prpl run examples/01_hello.prpl\n");
    out.push_str("prpl build examples/01_hello.prpl -o ./hello_bin && ./hello_bin\n");
    out.push_str("```\n\n");

    for e in entries {
        for line in &e.prose {
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("\n```prpl\n");
        out.push_str(&e.recipe);
        out.push_str("\n```\n\nOutput:\n\n```text\n");
        out.push_str(e.stdout.trim_end());
        out.push_str("\n```\n\n");
        let _ = writeln!(
            out,
            "Verified native test: `{}` (fingerprint `{}`).\n",
            e.test_name, e.fingerprint
        );
    }

    append_readme_guides_and_about(&mut out);
    out
}

fn append_readme_guides_and_about(out: &mut String) {
    out.push_str("## Documentation and Capability Guides\n\n");
    out.push_str("- Language Book: [docs/language/index.md](docs/language/index.md).\n");
    out.push_str(
        "- Compiler Internals Book: [docs/internals/index.md](docs/internals/index.md).\n",
    );
    out.push_str("- Syntax Reference: [docs/PRPL-Syntax.md](docs/PRPL-Syntax.md).\n");
    out.push_str(
        "- Full CLI Reference: [docs/guides/cli-reference.md](docs/guides/cli-reference.md).\n",
    );
    out.push_str(
        "- Building From Source: [docs/guides/building-from-source.md](docs/guides/building-from-source.md).\n",
    );
    out.push_str(
        "- Packages, Private Repos & Secrets: [docs/guides/packages-and-deps.md](docs/guides/packages-and-deps.md).\n",
    );
    out.push_str(
        "- Built-Ins & Standard Library: [docs/guides/stdlib-reference.md](docs/guides/stdlib-reference.md).\n",
    );
    out.push_str(
        "- Decorators, Quality, Spell & Profiling: [docs/guides/decorators-and-quality.md](docs/guides/decorators-and-quality.md).\n",
    );
    out.push_str(
        "- Cross-OS, SIMD, GPU & Embedded MCUs: [docs/guides/targets-and-os.md](docs/guides/targets-and-os.md).\n",
    );
    out.push_str(
        "- Honest Language Comparison: [docs/guides/language-comparison.md](docs/guides/language-comparison.md).\n",
    );
    out.push_str("- Memory Backends and `cluster.toml`: [docs/guides/memory-and-cluster.md](docs/guides/memory-and-cluster.md).\n");
    out.push_str("- OpenTelemetry Observability: [docs/guides/observability-otel.md](docs/guides/observability-otel.md).\n");
    out.push_str("- Distributed `@stage` and Checkpoints: [docs/guides/distributed-stages.md](docs/guides/distributed-stages.md).\n");
    out.push_str("- Packaging and Clean-Host Install: [docs/guides/packaging-install.md](docs/guides/packaging-install.md).\n");
    out.push_str("- Plain-English Glossary: [docs/guides/glossary.md](docs/guides/glossary.md).\n");
    out.push_str("- Runnable Examples: [examples/README.md](examples/README.md).\n");
    out.push_str("- Coding Guidelines: [docs/guidelines/CODING_GUIDELINES.md](docs/guidelines/CODING_GUIDELINES.md).\n");
    out.push_str("- STRIDE Threat Model: [docs/guidelines/THREAT_MODEL.md](docs/guidelines/THREAT_MODEL.md).\n");
    out.push_str("- Local Setup and Workflow: [docs/dev/LOCAL_SETUP.md](docs/dev/LOCAL_SETUP.md) and [docs/dev/WORKFLOW.md](docs/dev/WORKFLOW.md).\n\n");
    out.push_str("## About and License\n\n");
    out.push_str(
        "PRPL (`1.0.0-alpha.3`), created by Radoslav Sandov ([sndv.xyz](https://sndv.xyz)), is licensed under the MIT License.\n",
    );
    out.push_str("Source code and binaries ship under the [MIT License](LICENSE).\n");
}

fn render_books_kb_and_man(entries: &[DocEntry], files: &mut BTreeMap<PathBuf, String>) {
    let mut lang_pages = Vec::new();
    let mut internals_pages = Vec::new();
    let mut book_md = String::from("# PRPL Language Book\n\n");
    let mut kb = Vec::new();

    for e in entries {
        let page_md = render_entry_page(e);
        if let Some(slug) = e.target.strip_prefix("language/") {
            let rel = PathBuf::from(format!("docs/language/{slug}.md"));
            files.insert(rel, page_md.clone());
            lang_pages.push((slug.to_owned(), e.test_name.clone()));
            book_md.push_str(&page_md);
            book_md.push('\n');
        } else if let Some(slug) = e.target.strip_prefix("internals/") {
            let rel = PathBuf::from(format!("docs/internals/{slug}.md"));
            files.insert(rel, page_md);
            internals_pages.push((slug.to_owned(), e.test_name.clone()));
        }
        kb.push(KbEntry {
            id: e.target.clone(),
            title: e.test_name.clone(),
            summary: e.prose.join(" "),
            code: e.recipe.clone(),
            output: e.stdout.clone(),
            fingerprint: e.fingerprint.clone(),
        });
    }

    if !lang_pages.is_empty() {
        files.insert(
            PathBuf::from("docs/language/index.md"),
            render_book_index("PRPL Language Guide", &lang_pages),
        );
        files.insert(PathBuf::from("docs/language/book.md"), book_md);
    }
    if !internals_pages.is_empty() {
        files.insert(
            PathBuf::from("docs/internals/index.md"),
            render_book_index("PRPL Internals Guide", &internals_pages),
        );
    }
    if let Ok(kb_json) = serde_json::to_string_pretty(&kb) {
        files.insert(PathBuf::from("docs/kb.json"), format!("{kb_json}\n"));
    }
    files.insert(PathBuf::from("man/prpl.1"), render_man_page());
}

fn render_entry_page(e: &DocEntry) -> String {
    let mut out = String::new();
    for line in &e.prose {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("\n```prpl\n");
    out.push_str(&e.recipe);
    out.push_str("\n```\n\nOutput:\n\n```text\n");
    out.push_str(e.stdout.trim_end());
    out.push_str("\n```\n\n");
    let _ = writeln!(
        out,
        "Verified test: `{}` (`{}`).",
        e.test_name, e.fingerprint
    );
    out
}

fn render_book_index(heading: &str, pages: &[(String, String)]) -> String {
    let mut out = format!("# {heading}\n\n```mermaid\nflowchart LR\n");
    for (idx, (_slug, title)) in pages.iter().enumerate() {
        let _ = writeln!(out, "    n{idx}[\"{title}\"]");
        if idx > 0 {
            let _ = writeln!(out, "    n{} --> n{idx}", idx - 1);
        }
    }
    out.push_str("```\n\n## Chapters\n\n");
    for (slug, title) in pages {
        let _ = writeln!(out, "- [{title}]({slug}.md).");
    }
    out
}

const MAN_COMMANDS: &[(&str, &str)] = &[
    (
        "prpl init [--force] [dir]",
        "Scaffold a new runnable PRPL project with pkg.toml and tests",
    ),
    (
        "prpl run [--vm | --optimize] [--tree-shake] [--otel <mode>] <file.prpl>",
        "Run natively (C11) or on the Tier-0 reference VM",
    ),
    (
        "prpl build <file.prpl> [--tree-shake] [--optimize] [-o <out>]",
        "Compile native, LLVM SIMD, WASM, embedded, GPU, or OCI targets",
    ),
    (
        "prpl fmt [--check|--stdout] <file.prpl>",
        "Format PRPL source in-place to canonical prpl.gbnf form",
    ),
    (
        "prpl fix <file.prpl>",
        "Apply automated diagnostic fix patches",
    ),
    ("prpl repl", "Start interactive stateful PRPL REPL"),
    ("prpl lsp", "Start stdio JSON-RPC Language Server"),
    (
        "prpl learn [topic]",
        "Interactive PRPL quick lessons with verified snippets",
    ),
    (
        "prpl resume <checkpoint.json>",
        "Resume an authenticated serialized PRPL checkpoint",
    ),
    (
        "prpl check [--json] [--level N] <file>",
        "Run static type, soundness, level, and security checks",
    ),
    (
        "prpl test [--vm|--fuzz|--coverage|--update] <file>",
        "Run @unit, @integration, and @e2e test suites",
    ),
    (
        "prpl prove <file.prpl>",
        "Run SMT formal proofs with vendored Z3 / cvc5",
    ),
    (
        "prpl mutate <file.prpl>",
        "Run mutation testing with E044 exclusion audit",
    ),
    (
        "prpl sec <file.prpl>",
        "Run AppSec taint, secret, crypto, freeze, and license audit",
    ),
    (
        "prpl profile [--slots] [--otel-out <path>] <file>",
        "Profile wall timings, allocations, slab slots, and OTel spans",
    ),
    (
        "prpl ast [--json] <file.prpl>",
        "Inspect AST structure and compliance metrics",
    ),
    (
        "prpl shake <file.prpl>",
        "Report reachable and pruned symbols",
    ),
    (
        "prpl doc [--readme] [--check] [file]",
        "Generate or drift-check E2E-verified documentation",
    ),
    (
        "prpl sig [dir]",
        "Emit compact <2,000-token API and memory signature",
    ),
    (
        "prpl lock [--check|--frozen|--upgrade]",
        "Resolve, verify, or upgrade prpl.lock",
    ),
    (
        "prpl version [--explain|--auto|--pre|--set|--json]",
        "Compute compiler-verified SemVer bump and changelog",
    ),
    (
        "prpl publish [--registry dir] [--branch b]",
        "Verify policies, run backend tests, and publish a release",
    ),
    (
        "prpl completions <bash|zsh|fish|powershell>",
        "Generate shell tab-completion scripts",
    ),
    ("prpl help [--man]", "Show grouped help or roff man(1) page"),
];

fn render_man_page() -> String {
    let ver = env!("CARGO_PKG_VERSION");
    let mut out = format!(
        ".TH PRPL 1 \"2026-12-12\" \"prpl {ver}\" \"PRPL Manual\"\n\
         .SH NAME\n\
         prpl \\- compiled zero-GC systems language toolchain\n\
         .SH SYNOPSIS\n\
         .B prpl\n\
         \\fICOMMAND\\fR [\\fIOPTIONS\\fR] [\\fIFILE\\fR]\n\
         .SH DESCRIPTION\n\
         PRPL compiles readable code to fast native binaries without garbage collection.\n\
         .SH COMMANDS\n"
    );
    for (usage, summary) in MAN_COMMANDS {
        let _ = writeln!(out, ".TP\n.B {usage}\n{summary}");
    }
    out.push_str(
        ".SH EXIT STATUS\n\
         0 success, 1 check/test failure, 2 runtime fault, 3 compile/usage error, 4 internal error.\n",
    );
    out
}
