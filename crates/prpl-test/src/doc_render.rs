//! Render the outputs owned by an executed documentation suite.
use crate::docgen::{DocEntry, KbEntry};
use prpl_diag::Diagnostic;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

pub(super) fn render(
    file: &str,
    entries: &[DocEntry],
    readme_only: bool,
    syntax_reference: bool,
) -> Result<BTreeMap<PathBuf, String>, Vec<Diagnostic>> {
    let mut files = BTreeMap::new();
    let readme_entries: Vec<&DocEntry> = entries
        .iter()
        .filter(|e| e.target.starts_with("00-readme/") || e.target == "README.md")
        .collect();
    if readme_only && readme_entries.is_empty() {
        return Err(vec![prpl_diag::documentation::missing_readme_test(file)]);
    }
    if entries.is_empty() {
        return Err(vec![prpl_diag::documentation::no_lessons(file)]);
    }
    if !readme_entries.is_empty() {
        let quickstart = crate::starter_doc::verified_quickstart()?;
        let readme = prpl_config::readme::page(&quickstart, &readme_recipes(&readme_entries));
        files.insert(PathBuf::from("README.md"), readme);
        files.insert(
            PathBuf::from(prpl_config::readme::PROGRAMMING_SKILL),
            prpl_config::readme::programming_skill(&quickstart),
        );
        files.insert(
            PathBuf::from("docs/llms.txt"),
            prpl_config::cli::developer_reference(&quickstart),
        );
        files.insert(
            PathBuf::from(prpl_config::readme::FIRST_PROJECT_PATH),
            quickstart,
        );
    }

    if !readme_only {
        render_books_kb_and_man(entries, &mut files);
        if syntax_reference {
            let page = prpl_config::lessons::syntax_reference(|slug| {
                entries
                    .iter()
                    .find(|e| e.target == slug)
                    .map(render_example)
            })
            .map_err(|slug| vec![prpl_diag::documentation::missing_lesson(file, slug)])?;
            files.insert(prpl_config::lessons::SYNTAX_REFERENCE.into(), page);
        }
    }

    Ok(files)
}

fn readme_recipes(entries: &[&DocEntry]) -> String {
    let mut out = String::new();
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
            "Verified test: `{}` (fingerprint `{}`).\n",
            e.test_name, e.fingerprint
        );
    }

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
            summary: e.prose.join("\n"),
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
    files.insert(
        PathBuf::from("man/prpl.1"),
        prpl_config::cli::render_man_page(),
    );
}

fn render_entry_page(e: &DocEntry) -> String {
    let mut out = String::new();
    for line in &e.prose {
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
    out.push_str(&render_example(e));
    out.push('\n');
    out
}

fn render_example(e: &DocEntry) -> String {
    prpl_config::lessons::verified_example(&e.recipe, &e.stdout, &e.test_name, &e.fingerprint)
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

#[test]
fn unrelated_lessons_cannot_supply_a_missing_syntax_example() {
    let entry = DocEntry {
        target: "language/unrelated".to_owned(),
        test_name: "unrelated".to_owned(),
        prose: vec!["Print an integer.".to_owned()],
        recipe: "print(1)".to_owned(),
        stdout: "1".to_owned(),
        fingerprint: "abcdefabcdef".to_owned(),
    };
    assert!(render("lesson.prpl", std::slice::from_ref(&entry), false, true).is_err());
    let pages = render("lesson.prpl", &[entry], false, false).unwrap();
    assert!(!pages.contains_key(&PathBuf::from("docs/internals/index.md")));
}
