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
        let (agent_skill, agent_verify_skill) = crate::starter_doc::verified_agent_loop()?;
        let (mod_count, stdlib_md) = render_stdlib_catalog_summary();
        let footprint = crate::starter_doc::compute_repo_footprint_markdown(mod_count);
        let readme =
            prpl_config::readme::page(&quickstart, &readme_recipes(&readme_entries), &footprint);
        files.insert(PathBuf::from("README.md"), readme);
        files.insert(
            PathBuf::from(prpl_config::readme::PROGRAMMING_SKILL),
            prpl_config::readme::programming_skill(&quickstart),
        );
        files.insert(
            PathBuf::from(prpl_config::readme::AGENT_AUTHORING_SKILL),
            agent_skill,
        );
        files.insert(
            PathBuf::from(prpl_config::readme::AGENT_VERIFY_LOOP_SKILL),
            agent_verify_skill,
        );
        files.insert(
            PathBuf::from(prpl_config::readme::STDLIB_SKILL),
            prpl_config::readme::stdlib_skill(mod_count, &stdlib_md),
        );
        for (path, template) in prpl_config::readme::DOMAIN_SKILLS {
            files.insert(
                PathBuf::from(path),
                prpl_config::readme::render_domain_skill(template),
            );
        }
        files.insert(
            PathBuf::from("docs/llms.txt"),
            prpl_config::cli::developer_reference_with_stdlib(&quickstart, &stdlib_md),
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
                    .and_then(syntax_example)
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

// Only unwrap a plain, self-contained test. Refuse to drop imports or helpers.
fn syntax_example(entry: &DocEntry) -> Option<String> {
    if !entry
        .target
        .starts_with(prpl_config::lessons::SYNTAX_PROGRAMS)
    {
        return Some(render_example(entry));
    }
    let prefix = format!("test `{}` {{\n", entry.test_name);
    let body = entry.recipe.strip_prefix(&prefix)?.strip_suffix("\n}")?;
    let lines: Option<Vec<_>> = body
        .lines()
        .map(|line| match line {
            "" => Some(""),
            _ => line.strip_prefix("    "),
        })
        .collect();
    let program = lines?.join("\n");
    Some(prpl_config::lessons::verified_example(
        &program,
        &entry.stdout,
        &entry.test_name,
        &entry.fingerprint,
    ))
}

fn render_stdlib_catalog_summary() -> (usize, String) {
    let names: Vec<&str> = prpl_vm::std_module_names().collect();
    let mut out = String::new();
    let groups: &[(&str, &[&str])] = &[
        (
            "Data & codecs",
            &[
                "csv", "data", "encoding", "frame", "html", "json", "regex", "search", "text",
            ],
        ),
        (
            "Collections & sync",
            &[
                "array", "board", "bpe", "bytes", "map", "once", "pool", "queue", "set", "sort",
            ],
        ),
        (
            "System & I/O",
            &[
                "crypto", "db", "fs", "graph", "http", "log", "mem", "meta", "os", "probe",
                "testing", "time",
            ],
        ),
        (
            "Math & scientific",
            &[
                "decimal",
                "fft",
                "gpu",
                "integrate",
                "interpolate",
                "iso",
                "linalg",
                "math",
                "ndimage",
                "optimize",
                "plot",
                "signal",
                "sparse",
                "spatial",
                "stats",
            ],
        ),
    ];
    let mut covered = Vec::new();
    for (label, members) in groups {
        let present: Vec<String> = members
            .iter()
            .filter(|m| names.contains(m))
            .map(|m| {
                covered.push(*m);
                format!("`std/{m}`")
            })
            .collect();
        if !present.is_empty() {
            let _ = writeln!(out, "- **{label}**: {}.", present.join(", "));
        }
    }
    let extra: Vec<String> = names
        .iter()
        .filter(|m| !covered.contains(m))
        .map(|m| format!("`std/{m}`"))
        .collect();
    if !extra.is_empty() {
        let _ = writeln!(out, "- **More**: {}.", extra.join(", "));
    }
    (names.len(), out)
}

fn render_book_index(heading: &str, pages: &[(String, String)]) -> String {
    let mut out = format!("# {heading}\n\n## Chapters\n\n");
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
