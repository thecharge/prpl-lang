//! Extract the exact executable recipe printed in the book.

use crate::{TestRunConfig, run_test_source};
use prpl_diag::{Diagnostic, documentation};
use prpl_syntax::{
    SyntaxKind,
    ast::{Item, TestDecl},
    lex,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) fn execute(
    file: &str,
    test: &TestDecl,
    recipe: &str,
    work_dir: &Path,
) -> Result<String, Vec<Diagnostic>> {
    let config = TestRunConfig {
        base_dir: work_dir.to_owned(),
        ..TestRunConfig::default()
    };
    let report = run_test_source(file, recipe, &config);
    if !report.diagnostics.is_empty() {
        return Err(report.diagnostics);
    }
    if report.cases.is_empty() {
        return Err(vec![documentation::no_lessons(file)]);
    }
    if let Some(case) = report.cases.iter().find(|case| !case.passed) {
        return Err(vec![documentation::doc_test_failure(
            file,
            test.line,
            &test.name,
            &case.status_line(),
        )]);
    }
    Ok(report.cases.into_iter().map(|case| case.stdout).collect())
}

// A test span starts at the test keyword. Keep tier and runtime decorators,
// including multiline arguments, while omitting its publishing annotation.
fn executable_decorators<'a>(src: &'a str, test: &TestDecl) -> Vec<&'a str> {
    let prefix = &src[..test.span.start];
    let (tokens, _) = lex(prefix, "");
    let mut starts: Vec<_> = tokens
        .iter()
        .rev()
        .filter(|token| token.kind == SyntaxKind::At)
        .take(test.decorators.len())
        .map(|token| token.span.start)
        .collect();
    starts.reverse();
    starts.push(prefix.len());
    test.decorators
        .iter()
        .zip(starts.windows(2))
        .filter(|(decorator, _)| decorator.name != "doc")
        .map(|(_, span)| prefix[span[0]..span[1]].trim())
        .collect()
}

pub(super) fn build_standalone_recipe(src: &str, decls: &[Item], t: &TestDecl) -> String {
    let test_src = src.get(t.span.start..t.span.end).unwrap_or("").trim();
    let lines: Vec<&str> = src.lines().collect();
    let decl_slices: Vec<(String, String)> = decls
        .iter()
        .filter_map(|item| extract_decl_name_and_source(item, &lines))
        .collect();

    let selected = reachable_declarations(test_src, &decl_slices);

    let mut parts: Vec<&str> = decl_slices
        .iter()
        .enumerate()
        .filter_map(|(idx, (_, text))| selected[idx].then_some(text.as_str()))
        .collect();
    parts.extend(executable_decorators(src, t));
    parts.push(test_src);
    parts.join("\n\n")
}

fn is_http_app_decl(src: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "@get(",
        "@post(",
        "@put(",
        "@delete(",
        "@patch(",
        "@sse(",
        "@stream(",
        "@middleware",
        "@group(",
        "@validate(",
    ];
    PREFIXES.iter().any(|prefix| src.starts_with(prefix))
}

/// Consume each matching name once, including recursive groups and overloads.
fn reachable_declarations(test: &str, declarations: &[(String, String)]) -> Vec<bool> {
    let mut pending = BTreeMap::<&str, Vec<usize>>::new();
    for (index, (name, _)) in declarations.iter().enumerate() {
        pending.entry(name).or_default().push(index);
    }
    let mut needed = collect_ident_tokens(test);
    if test.contains("http.app()") {
        for (name, src) in declarations {
            if is_http_app_decl(src) {
                needed.insert(name.clone());
            }
        }
    }
    let mut selected = vec![false; declarations.len()];
    while let Some(name) = needed.pop_first() {
        if let Some(matches) = pending.remove(name.as_str()) {
            for index in matches {
                selected[index] = true;
                let source = &declarations[index].1;
                // A package path is a literal. Its components never name local dependencies.
                if !source.trim_start().starts_with("use ") {
                    needed.extend(collect_ident_tokens(source));
                }
            }
        }
    }
    selected
}

fn extract_decl_name_and_source(item: &Item, lines: &[&str]) -> Option<(String, String)> {
    match item {
        Item::Use {
            path, line, alias, ..
        } => {
            let alias = prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned();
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

#[test]
fn recipe_lines_are_one_based_inclusive_and_keep_final_identifiers() {
    let lines = ["first", "second"];
    assert_eq!(slice_lines(&lines, 1, 1).as_deref(), Some("first"));
    assert_eq!(slice_lines(&lines, 2, 3).as_deref(), Some("second"));
    for (start, end) in [(0, 1), (2, 1), (3, 3)] {
        assert_eq!(slice_lines(&lines, start, end), None);
    }
    assert!(collect_ident_tokens("let name = final_value").contains("final_value"));
}

#[test]
fn import_path_components_do_not_pull_in_other_bindings() {
    let declarations = [
        ("map".to_owned(), "use `std/map`".to_owned()),
        ("limits".to_owned(), "use `std/map` as limits".to_owned()),
    ];
    assert_eq!(
        reachable_declarations("limits.get()", &declarations),
        [false, true]
    );
}

#[test]
fn standalone_recipe_keeps_transitive_imports_in_source_order() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-test/doc_recipe_standalone_recipe_keeps_transitive_imports_in_so.prpl"
    ));
    let parsed = prpl_syntax::parse(source, "math.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let items = &parsed.program.items;
    let Item::TestDecl(test) = &items[3] else {
        panic!()
    };
    let recipe = build_standalone_recipe(source, items, test);
    let lines = source.lines().collect::<Vec<_>>();
    assert_eq!(recipe, [lines[0], lines[1], lines[3]].join("\n\n"));
}

#[test]
fn recursive_dependencies_include_all_overloads_once() {
    let declarations = [
        ("a", "b"),
        ("b", "a"),
        ("b", "c"),
        ("c", "c"),
        ("unused", "b"),
    ]
    .map(|(name, body)| (name.to_owned(), body.to_owned()));
    assert_eq!(
        reachable_declarations("a", &declarations),
        [true, true, true, true, false]
    );
}
