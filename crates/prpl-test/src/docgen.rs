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
        let recipe = src
            .get(t.span.start..t.span.end)
            .unwrap_or("")
            .trim()
            .to_owned();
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
    out.push_str("# PRPL Language\n\n");
    out.push_str("> Intuition follows form. Form follows function.\n\n");
    out.push_str(
        "PRPL is a strictly typed, zero-GC compiled systems language under the MIT license.\n",
    );
    out.push_str("Every example below comes from a passing native E2E test.\n\n");
    out.push_str("## Quick Start\n\n");
    out.push_str("```bash\n");
    out.push_str("cargo build -p prpl-cli\n");
    out.push_str(
        "./target/debug/prpl run prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/01_adults.prpl\n",
    );
    out.push_str("./target/debug/prpl build prototype/PRPL-Draft-6-E2E-v7/PRPL/examples/01_adults.prpl -o /tmp/adults\n");
    out.push_str("./target/debug/prpl test docs/readme_doc_test.prpl\n");
    out.push_str("./target/debug/prpl doc --readme --check\n");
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

    out.push_str("## Standards and Guides\n\n");
    out.push_str("- Coding guidelines: `docs/guidelines/CODING_GUIDELINES.md`\n");
    out.push_str("- STRIDE threat model: `docs/guidelines/THREAT_MODEL.md`\n");
    out.push_str("- Local setup guide: `docs/dev/LOCAL_SETUP.md`\n");
    out.push_str("- Local workflow guide: `docs/dev/WORKFLOW.md`\n");
    out.push_str("- OpenSpec v1.0 blueprint: `openspec/changes/deliver-compiled-prpl/design.md`\n");
    out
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

fn render_man_page() -> String {
    ".TH PRPL 1 \"PRPL 0.1.0\" \"PRPL Toolchain\" \"User Commands\"\n\
     .SH NAME\n\
     prpl \\- compiled zero-GC systems language toolchain\n\
     .SH SYNOPSIS\n\
     .B prpl\n\
     [run|build|check|fix|fmt|ast|sec|shake|test|mutate|doc|lock|version|profile|help|completions]\n\
     .SH EXIT STATUS\n\
     0 OK, 1 exit, 2 runtime fault (F001-F009), 3 compile error, 4 internal error.\n"
        .to_owned()
}
