//! Deterministic E2E documentation generator (`Task 5.7`):
//! emits `README.md`, `docs/language/`, `docs/internals/`, `docs/kb.json`,
//! and `man/prpl.1` atomically only when all tests pass, enforcing `E037`–`E039`
//! and ASD-STE100 ≤20-word sentences (`S-KB-1`..`S-KB-8`).

use crate::doc_recipe::build_standalone_recipe;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Expr, Item, Program, StrPart, TestDecl};
use prpl_syntax::parse;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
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
        let recipe = build_standalone_recipe(src, &decls, t);
        let stdout = crate::doc_recipe::execute(file, t, &recipe, work_dir)?;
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

    let curriculum = crate::curriculum::check(file, &seen_targets)?;
    let syntax_reference = curriculum.is_some_and(|manifest| manifest.syntax_reference);
    let files = crate::doc_render::render(file, &entries, readme_only, syntax_reference)?;
    Ok(DocBundle { files, entries })
}

/// Write a verified [`DocBundle`] to `root_dir`.
pub fn write_doc_bundle(bundle: &DocBundle, root_dir: &Path) -> Result<(), String> {
    for (rel, content) in &bundle.files {
        let full = root_dir.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    prpl_diag::error_text!(error_with_context),
                    parent.display(),
                    e
                )
            })?;
        }
        fs::write(&full, content).map_err(|e| {
            format!(
                prpl_diag::error_text!(error_with_context),
                full.display(),
                e
            )
        })?;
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
        diags.push(prpl_diag::documentation::missing_doc_prose(
            file, t.line, &t.name,
        ));
    }
    if target.is_empty()
        || target.contains("..")
        || target.starts_with('/')
        || !seen.insert(target.to_owned())
    {
        diags.push(prpl_diag::documentation::doc_target(file, t.line, target));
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
                diags.push(prpl_diag::documentation::doc_sentence_length(
                    file, t.line, words,
                ));
            }
        }
    }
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
