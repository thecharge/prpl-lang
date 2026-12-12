//! Markdown and JSON rendering helpers for `kb_doc`.

use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct KbPage {
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) prose: String,
    pub(crate) recipe: String,
    pub(crate) helpers: Vec<String>,
    pub(crate) output: String,
    pub(crate) test_name: String,
    pub(crate) file_name: String,
    pub(crate) line: usize,
    pub(crate) fingerprint: String,
}

#[derive(serde::Serialize)]
struct KbJsonPage<'a> {
    path: &'a str,
    title: &'a str,
    prose: &'a str,
    recipe: &'a str,
    helpers: &'a [String],
    output: &'a str,
    test: &'a str,
    file: &'a str,
    line: usize,
    fingerprint: &'a str,
}

#[derive(serde::Serialize)]
struct KbJsonDoc<'a> {
    title: &'a str,
    sections: &'a BTreeMap<String, String>,
    pages: Vec<KbJsonPage<'a>>,
}

fn render_kb_page(i: usize, pg: &KbPage, pages: &[KbPage]) -> String {
    let mut body = vec![format!("# {}", pg.title), String::new()];
    if !pg.prose.is_empty() {
        body.push(pg.prose.clone());
        body.push(String::new());
    }
    body.extend([
        "## Recipe".to_owned(),
        String::new(),
        format!("```prpl\n{}\n```", pg.recipe.trim_end()),
        String::new(),
    ]);
    if !pg.helpers.is_empty() {
        body.extend([
            "## Helpers".to_owned(),
            String::new(),
            "The recipe uses these declarations from the same file.".to_owned(),
            String::new(),
            format!("```prpl\n{}\n```", pg.helpers.join("\n\n").trim_end()),
            String::new(),
        ]);
    }
    body.push("## Output".to_owned());
    body.push(String::new());
    if pg.output.trim().is_empty() {
        body.push("This recipe prints nothing. Its checks pass.".to_owned());
    } else {
        body.push(format!("```console\n{}\n```", pg.output.trim_end()));
    }
    body.extend([
        String::new(),
        "---".to_owned(),
        String::new(),
        format!(
            "Verified by the test `{}` in `{}` (line {}). It passes in the tree and slab backends. Fingerprint: `{}`.",
            pg.test_name, pg.file_name, pg.line, pg.fingerprint
        ),
        String::new(),
    ]);
    let mut nav = Vec::new();
    if i > 0 {
        nav.push(format!(
            "Back: [{}]({}.md)",
            pages[i - 1].title,
            rel_path(&pg.path, &pages[i - 1].path)
        ));
    }
    if i + 1 < pages.len() {
        nav.push(format!(
            "Next: [{}]({}.md)",
            pages[i + 1].title,
            rel_path(&pg.path, &pages[i + 1].path)
        ));
    }
    if !nav.is_empty() {
        body.push(nav.join(" · "));
        body.push(String::new());
    }
    body.join("\n")
}

fn render_folder_index(
    title: &str,
    sections: &BTreeMap<String, String>,
    pages: &[KbPage],
    folder: &str,
) -> String {
    let mut kids = BTreeSet::new();
    for s in sections.keys().filter(|s| parent_of(s) == folder) {
        kids.insert(child_of(folder, s));
    }
    for pg in pages.iter().filter(|pg| parent_of(&pg.path) == folder) {
        kids.insert(child_of(folder, &pg.path));
    }
    let heading = if folder.is_empty() {
        title
    } else {
        sections.get(folder).map_or(title, String::as_str)
    };
    let mut lines = vec![format!("# {heading}"), String::new()];
    if folder.is_empty() {
        let noun = if pages.len() == 1 { "page" } else { "pages" };
        lines.extend([
            format!(
                "This book has {} {noun}. A passing test made each page.",
                pages.len()
            ),
            String::new(),
            "```mermaid".to_owned(),
            "graph TD".to_owned(),
            format!("    root[\"{title}\"]"),
        ]);
        for (s, stitle) in sections {
            lines.push(format!(
                "    {} --> {}[\"{stitle}\"]",
                node_id(parent_of(s)),
                node_id(s)
            ));
        }
        lines.push("```".to_owned());
        lines.push(String::new());
    }
    for k in kids {
        let full = if folder.is_empty() {
            k.clone()
        } else {
            format!("{folder}/{k}")
        };
        if let Some(stitle) = sections.get(&full) {
            lines.push(format!("- [{stitle}]({k}/index.md)"));
        } else if let Some(pg) = pages.iter().find(|p| p.path == full) {
            lines.push(format!("- [{}]({k}.md)", pg.title));
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

fn render_book_md(title: &str, sections: &BTreeMap<String, String>, pages: &[KbPage]) -> String {
    let mut book = vec![format!("# {title}"), String::new()];
    let mut last_segs: Vec<String> = Vec::new();
    for pg in pages {
        let parts: Vec<&str> = pg.path.split('/').collect();
        let segs: Vec<String> = parts[..parts.len().saturating_sub(1)]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        for k in 0..segs.len() {
            if last_segs.get(..=k) != Some(&segs[..=k]) {
                let sec_key = segs[..=k].join("/");
                let sec_title = sections
                    .get(&sec_key)
                    .map_or(sec_key.as_str(), String::as_str);
                book.push(format!("{} {sec_title}", "#".repeat(k + 2)));
                book.push(String::new());
            }
        }
        last_segs.clone_from(&segs);
        book.push(format!("{} {}", "#".repeat(segs.len() + 2), pg.title));
        book.push(String::new());
        if !pg.prose.is_empty() {
            book.push(pg.prose.clone());
            book.push(String::new());
        }
        book.push(format!("```prpl\n{}\n```", pg.recipe.trim_end()));
        book.push(String::new());
        if !pg.helpers.is_empty() {
            book.push(format!(
                "```prpl\n{}\n```",
                pg.helpers.join("\n\n").trim_end()
            ));
            book.push(String::new());
        }
        if !pg.output.trim().is_empty() {
            book.extend([
                "Output:".to_owned(),
                String::new(),
                format!("```console\n{}\n```", pg.output.trim_end()),
                String::new(),
            ]);
        }
    }
    book.join("\n")
}

pub(crate) fn render_kb_files(
    title: &str,
    sections: &BTreeMap<String, String>,
    pages: &[KbPage],
) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for (i, pg) in pages.iter().enumerate() {
        files.insert(format!("{}.md", pg.path), render_kb_page(i, pg, pages));
    }
    let mut folders: BTreeSet<String> = sections.keys().cloned().collect();
    folders.insert(String::new());
    for folder in folders {
        let index_key = if folder.is_empty() {
            "index.md".to_owned()
        } else {
            format!("{folder}/index.md")
        };
        files.insert(
            index_key,
            render_folder_index(title, sections, pages, &folder),
        );
    }
    files.insert("book.md".to_owned(), render_book_md(title, sections, pages));

    let kb_doc = KbJsonDoc {
        title,
        sections,
        pages: pages
            .iter()
            .map(|pg| KbJsonPage {
                path: &pg.path,
                title: &pg.title,
                prose: &pg.prose,
                recipe: &pg.recipe,
                helpers: &pg.helpers,
                output: &pg.output,
                test: &pg.test_name,
                file: &pg.file_name,
                line: pg.line,
                fingerprint: &pg.fingerprint,
            })
            .collect(),
    };
    let kb_str = format!(
        "{}\n",
        serde_json::to_string_pretty(&kb_doc).unwrap_or_else(|_| "{}".to_owned())
    );
    files.insert("kb.json".to_owned(), kb_str);
    files
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(p, _)| p)
}

fn child_of(folder: &str, path: &str) -> String {
    let rest = if folder.is_empty() {
        path
    } else {
        path.get(folder.len() + 1..).unwrap_or(path)
    };
    rest.split('/').next().unwrap_or(rest).to_owned()
}

fn node_id(path: &str) -> String {
    if path.is_empty() {
        "root".to_owned()
    } else {
        let mut s = "n_".to_owned();
        for ch in path.chars() {
            if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
                s.push(ch);
            } else {
                s.push('_');
            }
        }
        s
    }
}

fn rel_path(from_path: &str, to_path: &str) -> String {
    let up = from_path.matches('/').count();
    format!("{}{to_path}", "../".repeat(up))
}
