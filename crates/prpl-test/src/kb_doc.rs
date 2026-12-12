//! P0-compatible `kb.toml` book generator & drift checker (`S-KB-1..10`, `E037`–`E039`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Block, ElseBranch, Expr, ForKind, Item, Program, Stmt, StrPart, TestDecl};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

/// Outcome of running `prpl doc` on a `kb.toml` book package.
#[derive(Debug, Clone)]
pub struct KbDocOutcome {
    /// Exit code (`0` ok, `1` test failed or drift, `3` compile/doc validation error).
    pub exit_code: u8,
    /// Standard output lines.
    pub stdout: String,
    /// Standard error lines.
    pub stderr: String,
    /// Compile/validation diagnostics (`E037`–`E039`).
    pub diagnostics: Vec<Diagnostic>,
}

struct KbPage {
    path: String,
    title: String,
    prose: String,
    recipe: String,
    helpers: Vec<String>,
    output: String,
    test_name: String,
    file_name: String,
    line: usize,
    fingerprint: String,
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

/// Run `prpl doc` (or `prpl doc --check`) for a package containing `kb.toml`.
#[allow(clippy::too_many_lines)]
pub fn run_kb_doc(file: &str, src: &str, work_dir: &Path, check_only: bool) -> KbDocOutcome {
    let kb_path = work_dir.join("kb.toml");
    let Ok(kb_raw) = fs::read_to_string(&kb_path) else {
        return KbDocOutcome {
            exit_code: 3,
            stdout: String::new(),
            stderr: String::new(),
            diagnostics: vec![Diagnostic::error(
                "E037",
                kb_path.display().to_string(),
                1,
                "kb.toml is missing",
                "The book needs its section titles and order.",
                "Add kb.toml with [book] title and [sections].",
            )],
        };
    };
    let Ok(kb_val) = toml::from_str::<toml::Value>(&kb_raw) else {
        return KbDocOutcome {
            exit_code: 3,
            stdout: String::new(),
            stderr: String::new(),
            diagnostics: vec![Diagnostic::error(
                "E037",
                kb_path.display().to_string(),
                1,
                "kb.toml is not valid TOML",
                "The book manifest could not be parsed.",
                "Fix the TOML syntax in kb.toml.",
            )],
        };
    };

    let book_title = kb_val
        .get("book")
        .and_then(|b| b.get("title"))
        .and_then(toml::Value::as_str)
        .unwrap_or("Book")
        .to_owned();
    let mut sections: BTreeMap<String, String> = BTreeMap::new();
    if let Some(sec_tbl) = kb_val.get("sections").and_then(toml::Value::as_table) {
        for (k, v) in sec_tbl {
            if let Some(s) = v.as_str() {
                sections.insert(k.clone(), s.to_owned());
            }
        }
    }

    // Validate section names
    for folder in sections.keys() {
        if !folder.split('/').all(is_valid_segment) {
            return err_outcome(Diagnostic::error(
                "E038",
                kb_path.display().to_string(),
                1,
                format!("the section {folder} has the wrong form"),
                "Each part is two digits, a dash, and lowercase words.",
                "Write a section like \"03-loops\".",
            ));
        }
    }

    let parsed = parse(src, file);
    if !parsed.diags.is_empty() {
        return KbDocOutcome {
            exit_code: 3,
            stdout: String::new(),
            stderr: String::new(),
            diagnostics: parsed.diags,
        };
    }

    let src_lines: Vec<&str> = src.lines().collect();
    let file_base = Path::new(file)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(file)
        .to_owned();

    // Collect non-test decls for execution + helper extraction
    let mut decl_items: Vec<Item> = Vec::new();
    let mut named_decls: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    let mut tests: Vec<&TestDecl> = Vec::new();
    for item in &parsed.program.items {
        match item {
            Item::TestDecl(td) => tests.push(td),
            Item::FnDecl(fd) => {
                decl_items.push(item.clone());
                let start = first_decl_line(fd.line, &fd.decorators);
                named_decls
                    .entry(fd.name.clone())
                    .or_default()
                    .push((start, fd.end_line));
            }
            Item::TypeDecl(td) => {
                decl_items.push(item.clone());
                let start = first_decl_line(td.line, &td.decorators);
                named_decls
                    .entry(td.name.clone())
                    .or_default()
                    .push((start, td.line));
            }
            Item::EnumDecl(ed) => {
                decl_items.push(item.clone());
                let start = first_decl_line(ed.line, &ed.decorators);
                named_decls
                    .entry(ed.name.clone())
                    .or_default()
                    .push((start, ed.line));
            }
            Item::Use { .. } | Item::Export { .. } | Item::ExternDecl(_) => {
                decl_items.push(item.clone());
            }
            _ => {}
        }
    }

    let mut seen_paths: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_slots: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut pending: Vec<(&TestDecl, String, String, String)> = Vec::new();

    for td in &tests {
        let Some((doc_path, dline)) = extract_doc_attr(td) else {
            continue;
        };
        let segs: Vec<&str> = doc_path.split('/').collect();
        for s in &segs {
            if !is_valid_segment(s) {
                return err_outcome(Diagnostic::error(
                    "E038",
                    file,
                    dline,
                    format!("the doc path part {s} has the wrong form"),
                    "Each part is two digits, a dash, and lowercase words.",
                    "Write a part like \"03-loops\".",
                ));
            }
        }
        for k in 1..segs.len() {
            let folder = segs[..k].join("/");
            if !sections.contains_key(&folder) {
                return err_outcome(Diagnostic::error(
                    "E037",
                    file,
                    dline,
                    format!("the section {folder} is not in kb.toml"),
                    "Every folder of the book needs a title in kb.toml.",
                    format!("Add \"{folder}\" = \"Title\" under [sections]."),
                ));
            }
        }
        if seen_paths.contains_key(&doc_path) || sections.contains_key(&doc_path) {
            return err_outcome(Diagnostic::error(
                "E038",
                file,
                dline,
                format!("two pages use the path {doc_path}"),
                "Each doc page must have a unique path.",
                "Give each page its own path.",
            ));
        }
        let parent_dir = segs[..segs.len() - 1].join("/");
        let num_slot = segs[segs.len() - 1].get(..2).unwrap_or("").to_owned();
        if seen_slots.contains_key(&(parent_dir.clone(), num_slot.clone())) {
            return err_outcome(Diagnostic::error(
                "E038",
                file,
                dline,
                format!("two pages have the number {num_slot} in one section"),
                "Each page in a section needs its own two-digit number.",
                "Give each page its own number.",
            ));
        }
        let label = format!("test \"{}\"", td.name);
        seen_paths.insert(doc_path.clone(), label.clone());
        seen_slots.insert((parent_dir, num_slot), label);

        let prose_lines = extract_prose_above(&src_lines, first_decl_line(td.line, &td.decorators));
        let Some(first_prose) = prose_lines.first() else {
            return err_outcome(Diagnostic::error(
                "E039",
                file,
                td.line,
                format!("the doc test \"{}\" has no title", td.name),
                "The first /// line must be a heading.",
                "Add /// # Title above the test.",
            ));
        };
        let Some(title_raw) = first_prose.strip_prefix("# ") else {
            return err_outcome(Diagnostic::error(
                "E039",
                file,
                td.line,
                format!("the doc test \"{}\" has no title", td.name),
                "The first /// line must be a heading.",
                "Add /// # Title above the test.",
            ));
        };
        if let Some(bad_sent) = first_long_sentence(&prose_lines) {
            return err_outcome(Diagnostic::error(
                "E039",
                file,
                td.line,
                "a doc sentence has more than 20 words",
                format!("The sentence is: {bad_sent}"),
                "Split it into two sentences.",
            ));
        }
        let title = title_raw.trim().to_owned();
        let prose = prose_lines[1..].join("\n").trim().to_owned();
        pending.push((td, doc_path, title, prose));
    }

    // Execute every test (doc tests and non-doc tests in the file)
    let mut stdout_log = String::new();
    let mut failed_count = 0usize;
    let mut outputs: BTreeMap<usize, String> = BTreeMap::new();
    for (idx, td) in tests.iter().enumerate() {
        let mut items = decl_items.clone();
        for st in &td.body.stmts {
            items.push(Item::Stmt(st.clone()));
        }
        let prog = Program { items };
        let res = run_program(
            &prog,
            &VmConfig {
                base_dir: work_dir.to_path_buf(),
                ..VmConfig::default()
            },
        );
        if res.exit_code != 0 {
            failed_count += 1;
            let detail = res
                .fault
                .map(|f| format!("{}: {}", f.code, f.message))
                .or(res.exit_message)
                .unwrap_or_else(|| format!("exit {}", res.exit_code));
            let _ = writeln!(stdout_log, "FAIL {}\n     {detail}", td.name);
        } else {
            outputs.insert(idx, res.stdout);
        }
    }
    if failed_count > 0 {
        let noun = if failed_count == 1 { "test" } else { "tests" };
        let _ = writeln!(
            stdout_log,
            "No pages were written. {failed_count} {noun} failed."
        );
        return KbDocOutcome {
            exit_code: 1,
            stdout: stdout_log,
            stderr: String::new(),
            diagnostics: Vec::new(),
        };
    }

    // Build KbPage structs in path order
    let mut pages = Vec::new();
    for (td, doc_path, title, prose) in pending {
        let test_idx = tests.iter().position(|t| std::ptr::eq(*t, td)).unwrap_or(0);
        let output = outputs.get(&test_idx).cloned().unwrap_or_default();
        let recipe = extract_source_block(
            &src_lines,
            first_decl_line(td.line, &td.decorators),
            td.body.end_line,
            true,
        );
        let used_helpers = find_used_helpers(td, &named_decls, &src_lines);
        let fp = compute_kb_fingerprint(&recipe, &used_helpers, &output);
        pages.push(KbPage {
            path: doc_path,
            title,
            prose,
            recipe,
            helpers: used_helpers,
            output,
            test_name: td.name.clone(),
            file_name: file_base.clone(),
            line: td.line,
            fingerprint: fp,
        });
    }
    pages.sort_by(|a, b| a.path.cmp(&b.path));

    let rendered = render_kb_files(&book_title, &sections, &pages);
    let docs_dir = work_dir.join("docs");

    if check_only {
        let mut stale = Vec::new();
        for (rel, expected) in &rendered {
            let full = docs_dir.join(rel);
            match fs::read_to_string(&full) {
                Ok(existing) if existing == *expected => {}
                _ => stale.push(rel.clone()),
            }
        }
        if stale.is_empty() {
            return KbDocOutcome {
                exit_code: 0,
                stdout: "The docs match the tests.\n".to_owned(),
                stderr: String::new(),
                diagnostics: Vec::new(),
            };
        }
        let mut out = String::new();
        for s in &stale {
            let _ = writeln!(out, "out of date: {s}");
        }
        let _ = writeln!(
            out,
            "{} file(s) are out of date. Run prpl doc.",
            stale.len()
        );
        return KbDocOutcome {
            exit_code: 1,
            stdout: out,
            stderr: String::new(),
            diagnostics: Vec::new(),
        };
    }

    for (rel, content) in &rendered {
        let full = docs_dir.join(rel);
        if let Some(parent) = full.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&full, content);
    }
    KbDocOutcome {
        exit_code: 0,
        stdout: format!("Wrote {} page(s) to {}.\n", pages.len(), docs_dir.display()),
        stderr: String::new(),
        diagnostics: Vec::new(),
    }
}

fn err_outcome(diag: Diagnostic) -> KbDocOutcome {
    KbDocOutcome {
        exit_code: 3,
        stdout: String::new(),
        stderr: String::new(),
        diagnostics: vec![diag],
    }
}

fn is_valid_segment(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_digit() || !b[1].is_ascii_digit() || b[2] != b'-' {
        return false;
    }
    let rest = &s[3..];
    !rest.is_empty()
        && !rest.starts_with('-')
        && !rest.ends_with('-')
        && !rest.contains("--")
        && rest
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn extract_doc_attr(td: &TestDecl) -> Option<(String, usize)> {
    for d in &td.decorators {
        if d.name == "doc" {
            if let [Expr::Str { parts, .. }] = d.args.as_slice() {
                let mut s = String::new();
                for p in parts {
                    if let StrPart::Literal(l) = p {
                        s.push_str(l);
                    }
                }
                return Some((s, d.line));
            }
            return Some((String::new(), d.line));
        }
    }
    None
}

fn first_decl_line(line: usize, decs: &[prpl_syntax::ast::Decorator]) -> usize {
    decs.iter().map(|d| d.line).fold(line, usize::min)
}

fn extract_prose_above(lines: &[&str], first_line: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut idx = first_line.saturating_sub(2);
    if first_line < 2 {
        return out;
    }
    while let Some(raw) = lines.get(idx) {
        let trimmed = raw.trim_start();
        let Some(after) = trimmed.strip_prefix("///") else {
            break;
        };
        let cleaned = after.strip_prefix(' ').unwrap_or(after);
        out.push(cleaned.to_owned());
        if idx == 0 {
            break;
        }
        idx -= 1;
    }
    out.reverse();
    out
}

fn first_long_sentence(prose: &[String]) -> Option<String> {
    let mut in_fence = false;
    for line in prose {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let cleaned = strip_inline_code_and_prefix(trimmed);
        for sent in split_sentences(&cleaned) {
            let words = sent
                .split_whitespace()
                .filter(|w| w.chars().any(char::is_alphanumeric))
                .count();
            if words > 20 {
                return Some(sent.to_owned());
            }
        }
    }
    None
}

fn strip_inline_code_and_prefix(s: &str) -> String {
    let mut rest = s.trim_start_matches('#').trim_start();
    if let Some(after) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* ")) {
        rest = after;
    }
    let mut out = String::new();
    let mut in_code = false;
    for ch in rest.chars() {
        if ch == '`' {
            if !in_code {
                out.push('X');
            }
            in_code = !in_code;
        } else if !in_code {
            out.push(ch);
        }
    }
    out
}

fn split_sentences(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if matches!(bytes[i], b'.' | b'!' | b'?') && bytes.get(i + 1) == Some(&b' ') {
            out.push(s[start..=i].trim());
            start = i + 2;
        }
    }
    if start < s.len() {
        out.push(s[start..].trim());
    }
    out
}

fn extract_source_block(
    lines: &[&str],
    start_line: usize,
    end_line: usize,
    skip_doc: bool,
) -> String {
    let lo = start_line.saturating_sub(1);
    let hi = end_line.min(lines.len());
    lines[lo..hi]
        .iter()
        .copied()
        .filter(|l| !skip_doc || !l.trim().starts_with("@doc("))
        .collect::<Vec<_>>()
        .join("\n")
}

fn find_used_helpers(
    td: &TestDecl,
    named_decls: &BTreeMap<String, Vec<(usize, usize)>>,
    lines: &[&str],
) -> Vec<String> {
    let mut refs = BTreeSet::new();
    collect_block_idents(&td.body, &mut refs);
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for r in refs {
        if let Some(list) = named_decls.get(&r) {
            spans.extend(list.iter().copied());
        }
    }
    spans.sort_unstable();
    spans.dedup();
    spans
        .into_iter()
        .map(|(s, e)| extract_source_block(lines, s, e, false))
        .collect()
}

fn collect_block_idents(block: &Block, out: &mut BTreeSet<String>) {
    for s in &block.stmts {
        collect_stmt_idents(s, out);
    }
}

fn collect_stmt_idents(stmt: &Stmt, out: &mut BTreeSet<String>) {
    match stmt {
        Stmt::Let { value: e, .. }
        | Stmt::Expr { expr: e, .. }
        | Stmt::Yield { value: e, .. }
        | Stmt::Defer { expr: e, .. }
        | Stmt::Return { value: Some(e), .. }
        | Stmt::Exit {
            message: Some(e), ..
        } => collect_expr_idents(e, out),
        Stmt::Assign { target, value, .. } => {
            collect_expr_idents(target, out);
            collect_expr_idents(value, out);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            collect_expr_idents(cond, out);
            collect_block_idents(then_block, out);
            if let Some(ElseBranch::Block(b)) = else_branch {
                collect_block_idents(b, out);
            } else if let Some(ElseBranch::ElseIf(inner)) = else_branch {
                collect_stmt_idents(inner, out);
            }
        }
        _ => {}
    }
}

fn collect_expr_idents(expr: &Expr, out: &mut BTreeSet<String>) {
    match expr {
        Expr::Ident { name, .. } => {
            out.insert(name.clone());
        }
        Expr::Call { callee, args, .. } => {
            collect_expr_idents(callee, out);
            for (_, a) in args {
                collect_expr_idents(a, out);
            }
        }
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            collect_expr_idents(left, out);
            collect_expr_idents(right, out);
        }
        Expr::Unary { expr: e, .. } | Expr::Or { left: e, .. } | Expr::Field { value: e, .. } => {
            collect_expr_idents(e, out);
        }
        Expr::As { expr: e, ty, .. } => {
            collect_expr_idents(e, out);
            if let prpl_syntax::ast::TypeExpr::Named { path, .. } = ty
                && let Some(name) = path.last()
            {
                out.insert(name.clone());
            }
        }
        Expr::List { items, .. } => {
            for (_, it) in items {
                collect_expr_idents(it, out);
            }
        }
        Expr::For { kind, body, .. } => {
            if let ForKind::Each { iter, .. } = kind {
                collect_expr_idents(iter, out);
            } else if let ForKind::While(c) = kind {
                collect_expr_idents(c, out);
            }
            collect_block_idents(body, out);
        }
        _ => {}
    }
}

fn compute_kb_fingerprint(recipe: &str, helpers: &[String], output: &str) -> String {
    let mut h = Sha256::new();
    h.update(recipe.as_bytes());
    h.update(b"\0");
    for helper in helpers {
        h.update(helper.as_bytes());
        h.update(b"\0");
    }
    h.update(output.as_bytes());
    h.update(b"\0");
    let digest = h.finalize();
    let mut hex = String::with_capacity(12);
    for b in &digest[..6] {
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

#[allow(clippy::too_many_lines)]
fn render_kb_files(
    title: &str,
    sections: &BTreeMap<String, String>,
    pages: &[KbPage],
) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for (i, pg) in pages.iter().enumerate() {
        let mut body = vec![format!("# {}", pg.title), String::new()];
        if !pg.prose.is_empty() {
            body.push(pg.prose.clone());
            body.push(String::new());
        }
        body.push("## Recipe".to_owned());
        body.push(String::new());
        body.push(format!("```prpl\n{}\n```", pg.recipe.trim_end()));
        body.push(String::new());
        if !pg.helpers.is_empty() {
            body.push("## Helpers".to_owned());
            body.push(String::new());
            body.push("The recipe uses these declarations from the same file.".to_owned());
            body.push(String::new());
            body.push(format!(
                "```prpl\n{}\n```",
                pg.helpers.join("\n\n").trim_end()
            ));
            body.push(String::new());
        }
        body.push("## Output".to_owned());
        body.push(String::new());
        if pg.output.trim().is_empty() {
            body.push("This recipe prints nothing. Its checks pass.".to_owned());
        } else {
            body.push(format!("```console\n{}\n```", pg.output.trim_end()));
        }
        body.push(String::new());
        body.push("---".to_owned());
        body.push(String::new());
        body.push(format!(
            "Verified by the test `{}` in `{}` (line {}). It passes in the tree and slab backends. Fingerprint: `{}`.",
            pg.test_name, pg.file_name, pg.line, pg.fingerprint
        ));
        body.push(String::new());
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
        files.insert(format!("{}.md", pg.path), body.join("\n"));
    }

    // Folder indexes
    let mut folders: BTreeSet<String> = BTreeSet::new();
    folders.insert(String::new());
    for s in sections.keys() {
        folders.insert(s.clone());
    }
    for folder in folders {
        let mut kids = BTreeSet::new();
        for s in sections.keys() {
            if parent_of(s) == folder {
                kids.insert(child_of(&folder, s));
            }
        }
        for pg in pages {
            if parent_of(&pg.path) == folder {
                kids.insert(child_of(&folder, &pg.path));
            }
        }
        let heading = if folder.is_empty() {
            title
        } else {
            sections.get(&folder).map_or(title, String::as_str)
        };
        let mut lines = vec![format!("# {heading}"), String::new()];
        if folder.is_empty() {
            let noun = if pages.len() == 1 { "page" } else { "pages" };
            lines.push(format!(
                "This book has {} {noun}. A passing test made each page.",
                pages.len()
            ));
            lines.push(String::new());
            lines.push("```mermaid".to_owned());
            lines.push("graph TD".to_owned());
            lines.push(format!("    root[\"{title}\"]"));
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
        let index_key = if folder.is_empty() {
            "index.md".to_owned()
        } else {
            format!("{folder}/index.md")
        };
        files.insert(index_key, lines.join("\n"));
    }

    // book.md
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
            book.push("Output:".to_owned());
            book.push(String::new());
            book.push(format!("```console\n{}\n```", pg.output.trim_end()));
            book.push(String::new());
        }
    }
    files.insert("book.md".to_owned(), book.join("\n"));

    // kb.json (exact P0 field order)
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
