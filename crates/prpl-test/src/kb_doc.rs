//! P0-compatible `kb.toml` book generator & drift checker (`S-KB-1..10`, `E037`–`E039`).

use crate::kb_render::{KbPage, render_kb_files};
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

struct PendingPage<'a> {
    td: &'a TestDecl,
    doc_path: String,
    title: String,
    prose: String,
}

fn load_kb_manifest(work_dir: &Path) -> Result<(String, BTreeMap<String, String>), KbDocOutcome> {
    let kb_path = work_dir.join("kb.toml");
    let kb_raw = fs::read_to_string(&kb_path).map_err(|_| {
        err_outcome(Diagnostic::error(
            "E037",
            kb_path.display().to_string(),
            1,
            "kb.toml is missing",
            "The book needs its section titles and order.",
            "Add kb.toml with [book] title and [sections].",
        ))
    })?;
    let kb_val = toml::from_str::<toml::Value>(&kb_raw).map_err(|_| {
        err_outcome(Diagnostic::error(
            "E037",
            kb_path.display().to_string(),
            1,
            "kb.toml is not valid TOML",
            "The book manifest could not be parsed.",
            "Fix the TOML syntax in kb.toml.",
        ))
    })?;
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
    for folder in sections.keys() {
        if !folder.split('/').all(is_valid_segment) {
            return Err(err_outcome(Diagnostic::error(
                "E038",
                kb_path.display().to_string(),
                1,
                format!("the section {folder} has the wrong form"),
                "Each part is two digits, a dash, and lowercase words.",
                "Write a section like \"03-loops\".",
            )));
        }
    }
    Ok((book_title, sections))
}

struct CollectedKbItems<'a> {
    decl_items: Vec<Item>,
    named_decls: BTreeMap<String, Vec<(usize, usize)>>,
    tests: Vec<&'a TestDecl>,
}

fn collect_kb_items(items: &[Item]) -> CollectedKbItems<'_> {
    let mut decl_items = Vec::new();
    let mut named_decls: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    let mut tests = Vec::new();
    for item in items {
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
    CollectedKbItems {
        decl_items,
        named_decls,
        tests,
    }
}

fn validate_doc_path(
    file: &str,
    dline: usize,
    doc_path: &str,
    sections: &BTreeMap<String, String>,
    seen_paths: &BTreeMap<String, String>,
    seen_slots: &BTreeMap<(String, String), String>,
) -> Result<(String, String), KbDocOutcome> {
    let segs: Vec<&str> = doc_path.split('/').collect();
    for s in &segs {
        if !is_valid_segment(s) {
            return Err(err_outcome(Diagnostic::error(
                "E038",
                file,
                dline,
                format!("the doc path part {s} has the wrong form"),
                "Each part is two digits, a dash, and lowercase words.",
                "Write a part like \"03-loops\".",
            )));
        }
    }
    for k in 1..segs.len() {
        let folder = segs[..k].join("/");
        if !sections.contains_key(&folder) {
            return Err(err_outcome(Diagnostic::error(
                "E037",
                file,
                dline,
                format!("the section {folder} is not in kb.toml"),
                "Every folder of the book needs a title in kb.toml.",
                format!("Add \"{folder}\" = \"Title\" under [sections]."),
            )));
        }
    }
    if seen_paths.contains_key(doc_path) || sections.contains_key(doc_path) {
        return Err(err_outcome(Diagnostic::error(
            "E038",
            file,
            dline,
            format!("two pages use the path {doc_path}"),
            "Each doc page must have a unique path.",
            "Give each page its own path.",
        )));
    }
    let parent_dir = segs[..segs.len() - 1].join("/");
    let num_slot = segs[segs.len() - 1].get(..2).unwrap_or("").to_owned();
    if seen_slots.contains_key(&(parent_dir.clone(), num_slot.clone())) {
        return Err(err_outcome(Diagnostic::error(
            "E038",
            file,
            dline,
            format!("two pages have the number {num_slot} in one section"),
            "Each page in a section needs its own two-digit number.",
            "Give each page its own number.",
        )));
    }
    Ok((parent_dir, num_slot))
}

fn validate_pending_pages<'a>(
    file: &str,
    src_lines: &[&str],
    sections: &BTreeMap<String, String>,
    tests: &[&'a TestDecl],
) -> Result<Vec<PendingPage<'a>>, KbDocOutcome> {
    let mut seen_paths = BTreeMap::new();
    let mut seen_slots = BTreeMap::new();
    let mut pending = Vec::new();
    for &td in tests {
        let Some((doc_path, dline)) = extract_doc_attr(td) else {
            continue;
        };
        let (parent_dir, num_slot) =
            validate_doc_path(file, dline, &doc_path, sections, &seen_paths, &seen_slots)?;
        let label = format!("test \"{}\"", td.name);
        seen_paths.insert(doc_path.clone(), label.clone());
        seen_slots.insert((parent_dir, num_slot), label);

        let prose_lines = extract_prose_above(src_lines, first_decl_line(td.line, &td.decorators));
        let Some(title_raw) = prose_lines.first().and_then(|l| l.strip_prefix("# ")) else {
            return Err(err_outcome(Diagnostic::error(
                "E039",
                file,
                td.line,
                format!("the doc test \"{}\" has no title", td.name),
                "The first /// line must be a heading.",
                "Add /// # Title above the test.",
            )));
        };
        if let Some(bad_sent) = first_long_sentence(&prose_lines) {
            return Err(err_outcome(Diagnostic::error(
                "E039",
                file,
                td.line,
                "a doc sentence has more than 20 words",
                format!("The sentence is: {bad_sent}"),
                "Split it into two sentences.",
            )));
        }
        pending.push(PendingPage {
            td,
            doc_path,
            title: title_raw.trim().to_owned(),
            prose: prose_lines[1..].join("\n").trim().to_owned(),
        });
    }
    Ok(pending)
}

fn execute_kb_tests(
    tests: &[&TestDecl],
    decl_items: &[Item],
    work_dir: &Path,
) -> Result<BTreeMap<usize, String>, KbDocOutcome> {
    let mut stdout_log = String::new();
    let mut failed_count = 0usize;
    let mut outputs = BTreeMap::new();
    for (idx, td) in tests.iter().enumerate() {
        let mut items = decl_items.to_vec();
        items.extend(td.body.stmts.iter().cloned().map(Item::Stmt));
        let res = run_program(
            &Program { items },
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
        return Err(KbDocOutcome {
            exit_code: 1,
            stdout: stdout_log,
            stderr: String::new(),
            diagnostics: Vec::new(),
        });
    }
    Ok(outputs)
}

fn write_or_check_kb_files(
    docs_dir: &Path,
    rendered: &BTreeMap<String, String>,
    page_count: usize,
    check_only: bool,
) -> KbDocOutcome {
    if check_only {
        let stale: Vec<&String> = rendered
            .iter()
            .filter(|(rel, expected)| {
                fs::read_to_string(docs_dir.join(rel)).ok().as_ref() != Some(*expected)
            })
            .map(|(rel, _)| rel)
            .collect();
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
    for (rel, content) in rendered {
        let full = docs_dir.join(rel);
        if let Some(parent) = full.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&full, content);
    }
    KbDocOutcome {
        exit_code: 0,
        stdout: format!("Wrote {page_count} page(s) to {}.\n", docs_dir.display()),
        stderr: String::new(),
        diagnostics: Vec::new(),
    }
}

/// Run `prpl doc` (or `prpl doc --check`) for a package containing `kb.toml`.
pub fn run_kb_doc(file: &str, src: &str, work_dir: &Path, check_only: bool) -> KbDocOutcome {
    let (book_title, sections) = match load_kb_manifest(work_dir) {
        Ok(v) => v,
        Err(out) => return out,
    };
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
    let collected = collect_kb_items(&parsed.program.items);
    let (decl_items, named_decls, tests) =
        (collected.decl_items, collected.named_decls, collected.tests);
    let pending = match validate_pending_pages(file, &src_lines, &sections, &tests) {
        Ok(v) => v,
        Err(out) => return out,
    };
    let outputs = match execute_kb_tests(&tests, &decl_items, work_dir) {
        Ok(v) => v,
        Err(out) => return out,
    };
    let mut pages: Vec<KbPage> = pending
        .into_iter()
        .map(|p| {
            let test_idx = tests
                .iter()
                .position(|t| std::ptr::eq(*t, p.td))
                .unwrap_or(0);
            let output = outputs.get(&test_idx).cloned().unwrap_or_default();
            let recipe = extract_source_block(
                &src_lines,
                first_decl_line(p.td.line, &p.td.decorators),
                p.td.body.end_line,
                true,
            );
            let helpers = find_used_helpers(p.td, &named_decls, &src_lines);
            let fingerprint = compute_kb_fingerprint(&recipe, &helpers, &output);
            KbPage {
                path: p.doc_path,
                title: p.title,
                prose: p.prose,
                recipe,
                helpers,
                output,
                test_name: p.td.name.clone(),
                file_name: file_base.clone(),
                line: p.td.line,
                fingerprint,
            }
        })
        .collect();
    pages.sort_by(|a, b| a.path.cmp(&b.path));
    let rendered = render_kb_files(&book_title, &sections, &pages);
    write_or_check_kb_files(&work_dir.join("docs"), &rendered, pages.len(), check_only)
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
