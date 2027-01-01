//! Multi-language file metrics, complexity/nesting extraction, secret and env-read scanning.

use crate::graph::HyperGraph;
use crate::pipeline::index_prpl_source_with_vectors;
use crate::red_green::QueryDb;
use crate::vector_embed::{NodeVectorRecord, embed_function_struct, embed_mut_site};
use prpl_constants::graph::{
    EDGE_IDX_ENV_READ, EDGE_IDX_FILE, EDGE_IDX_FN, EDGE_IDX_MUT_SITE, EDGE_IDX_SECURITY,
    MAX_CYCLOMATIC_COMPLEXITY, MAX_FILE_LINES, MAX_FN_LINES, MAX_NESTING_DEPTH, VEC_KIND_FN_STRUCT,
};
use std::path::Path;

struct FileCtx<'a> {
    rel: &'a str,
    file_key: &'a str,
    lang: &'a str,
    unit: &'a str,
}

struct ActiveFn {
    name: String,
    code_lines: usize,
    cc: u64,
    entry_depth: usize,
    cf_depth: usize,
    max_nest: usize,
    cf_stack: Vec<usize>,
    body_lines: Vec<String>,
}

pub(super) fn index_file_header_only(
    graph: &mut HyperGraph,
    rel: &str,
    file_key: &str,
    sha_node: &str,
    bytes: &[u8],
) {
    let text = String::from_utf8_lossy(bytes);
    let _ = emit_file_header_edge(graph, rel, file_key, sha_node, &text);
}

fn emit_file_header_edge(
    graph: &mut HyperGraph,
    rel: &str,
    file_key: &str,
    sha_node: &str,
    text: &str,
) -> (&'static str, String) {
    let lines = text.lines().count();
    let lang = detect_lang(rel);
    let unit = detect_unit(rel);
    let loc_bucket = if lines > MAX_FILE_LINES && is_code_lang(lang) {
        "loc_bucket:over_1000"
    } else {
        "loc_bucket:ok"
    };
    graph.add_edge(
        &[
            EDGE_IDX_FILE,
            file_key,
            &format!("lang:{lang}"),
            &unit,
            sha_node,
            loc_bucket,
        ],
        lines as u64,
        0,
    );
    (lang, unit)
}

pub(super) fn index_single_file(
    graph: &mut HyperGraph,
    vectors: &mut Vec<NodeVectorRecord>,
    rel: &str,
    file_key: &str,
    sha_node: &str,
    bytes: &[u8],
) {
    let text = String::from_utf8_lossy(bytes);
    let (lang, unit) = emit_file_header_edge(graph, rel, file_key, sha_node, &text);

    let ctx = FileCtx {
        rel,
        file_key,
        lang,
        unit: &unit,
    };
    if lang == "prpl" {
        let rep = index_prpl_source_with_vectors(graph, vectors, rel, &text);
        if rep.parse_errors > 0 {
            graph.add_edge(
                &["idx:parse_fail", file_key, "lang:prpl"],
                rep.parse_errors as u64,
                0,
            );
        }
    } else if lang == "python" {
        index_python_metrics(graph, vectors, &ctx, &text);
    } else if is_brace_lang(lang) {
        index_brace_metrics(graph, vectors, &ctx, &text);
    }

    if is_code_lang(lang) {
        scan_secrets_and_env(graph, file_key, lang, &text);
    }
}

fn index_brace_metrics(
    graph: &mut HyperGraph,
    vectors: &mut Vec<NodeVectorRecord>,
    ctx: &FileCtx<'_>,
    src: &str,
) {
    let mut cur_fn: Option<ActiveFn> = None;
    let mut brace_depth: usize = 0;

    for (idx, raw_line) in src.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if ctx.lang == "rust" && trimmed == "#[cfg(test)]" {
            break;
        }
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with("/*")
            || trimmed.starts_with('*')
        {
            continue;
        }
        if cur_fn.is_none()
            && let Some(name) = extract_fn_name(ctx.lang, trimmed)
        {
            cur_fn = Some(ActiveFn {
                name,
                code_lines: 0,
                cc: 1,
                entry_depth: brace_depth,
                cf_depth: 0,
                max_nest: 0,
                cf_stack: Vec::new(),
                body_lines: Vec::new(),
            });
        }

        let code = strip_quoted_strings(trimmed);
        let opens = code.matches('{').count();
        let closes = code.matches('}').count();
        let prev_depth = brace_depth;
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);

        if let Some(ref mut active) = cur_fn {
            active.code_lines += 1;
            active.body_lines.push(trimmed.to_string());
            update_control_flow_nesting(active, &code, prev_depth, brace_depth, opens);
            active.cc += count_branch_tokens(&code);
            record_brace_mut_sites(graph, vectors, ctx, &active.name, line_no, trimmed);
            if closes > 0 && brace_depth <= active.entry_depth {
                emit_fn_edge(graph, vectors, ctx, active);
                cur_fn = None;
            }
        }
    }
}

fn update_control_flow_nesting(
    active: &mut ActiveFn,
    code: &str,
    prev_depth: usize,
    new_depth: usize,
    opens: usize,
) {
    while active.cf_stack.last().is_some_and(|&d| new_depth <= d) {
        active.cf_stack.pop();
        active.cf_depth = active.cf_stack.len();
    }
    if opens > 0 && is_control_flow_header(code) {
        active.cf_stack.push(prev_depth);
        active.cf_depth = active.cf_stack.len();
        if active.cf_depth > active.max_nest {
            active.max_nest = active.cf_depth;
        }
    }
}

fn is_control_flow_header(code: &str) -> bool {
    let t = code.trim_start();
    t.starts_with("if ")
        || t.starts_with("else ")
        || t.starts_with("} else ")
        || t.starts_with("for ")
        || t.starts_with("while ")
        || t.starts_with("loop ")
        || t.starts_with("match ")
}

fn strip_quoted_strings(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if ch == '\'' && i + 2 < chars.len() && (chars[i + 2] == '\'' || chars[i + 1] == '\\') {
            i += if chars[i + 1] == '\\' { 4 } else { 3 };
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn emit_fn_edge(
    graph: &mut HyperGraph,
    vectors: &mut Vec<NodeVectorRecord>,
    ctx: &FileCtx<'_>,
    active: &ActiveFn,
) {
    let fn_lines = active.code_lines;
    let cc_bucket = if active.cc > MAX_CYCLOMATIC_COMPLEXITY as u64 {
        "cc_bucket:over_15"
    } else {
        "cc_bucket:ok"
    };
    let len_bucket = if fn_lines > MAX_FN_LINES {
        "fnlen_bucket:over_80"
    } else {
        "fnlen_bucket:ok"
    };
    let nest_bucket = if active.max_nest > MAX_NESTING_DEPTH {
        "nesting_bucket:over_4"
    } else {
        "nesting_bucket:ok"
    };
    let fn_key = format!("fn:{}::{}", ctx.rel, active.name);
    graph.add_edge(
        &[
            EDGE_IDX_FN,
            ctx.file_key,
            &fn_key,
            cc_bucket,
            len_bucket,
            nest_bucket,
        ],
        active.cc,
        fn_lines as u64,
    );
    if !active.body_lines.is_empty() {
        let body = active.body_lines.join("\n");
        let (qvec, body_t2_hash) =
            embed_function_struct(&body, active.cc, fn_lines, active.max_nest);
        vectors.push(NodeVectorRecord {
            node_key: fn_key,
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec,
            body_t2_hash,
        });
    }
}

fn record_brace_mut_sites(
    graph: &mut HyperGraph,
    vectors: &mut Vec<NodeVectorRecord>,
    ctx: &FileCtx<'_>,
    fn_name: &str,
    line_no: usize,
    trimmed: &str,
) {
    let op = if trimmed.starts_with("if ") || trimmed.contains(" if ") {
        Some("cond")
    } else if trimmed.starts_with("return ") {
        Some("return")
    } else if trimmed.contains(" == ")
        || trimmed.contains(" != ")
        || trimmed.contains(" >= ")
        || trimmed.contains(" <= ")
    {
        Some("cmp")
    } else {
        None
    };
    if let Some(op_name) = op {
        let mut_hash = QueryDb::digest_bytes(
            format!("{}::{fn_name}::{op_name}::{trimmed}", ctx.rel).as_bytes(),
        );
        let short_id = &mut_hash[..16];
        graph.add_edge(
            &[
                EDGE_IDX_MUT_SITE,
                ctx.file_key,
                ctx.unit,
                &format!("lang:{}", ctx.lang),
                &format!("mut_op:{op_name}"),
                &format!("mut_id:{short_id}"),
                &format!("line:{line_no}"),
            ],
            1,
            0,
        );
        vectors.push(embed_mut_site(
            format!("mut:{}::{short_id}", ctx.rel),
            op_name,
            trimmed,
            line_no,
        ));
    }
}

const SECRET_PATTERNS: &[(&[&str], &str)] = &[
    (
        &["ghp_", "github_pat_", "gho_", "ghs_"],
        "rule:hardcoded_github_token",
    ),
    (
        &["sk-live-", "sk-ant-", "xoxb-", "xoxp-"],
        "rule:hardcoded_provider_token",
    ),
];

fn is_private_key_header(line: &str) -> bool {
    line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----")
}

fn detect_secret_rule(line: &str) -> Option<&'static str> {
    if (line.contains("AKIA") || line.contains("ASIA"))
        && line.len() >= 20
        && !line.contains("EXAMPLE")
    {
        return Some("rule:hardcoded_aws_key");
    }
    if is_private_key_header(line) {
        return Some("rule:hardcoded_private_key");
    }
    for (needles, rule) in SECRET_PATTERNS {
        if needles.iter().any(|n| line.contains(n)) {
            return Some(rule);
        }
    }
    None
}

fn has_call_token(code: &str, needle: &str) -> bool {
    let bytes = code.as_bytes();
    let mut start = 0;
    while let Some(rel) = code[start..].find(needle) {
        let idx = start + rel;
        let prev = idx.checked_sub(1).map(|i| bytes[i]);
        if !prev.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn detect_unsafe_sink_rule(lang: &str, code: &str) -> Option<&'static str> {
    if lang == "c11" {
        for banned in ["strcpy(", "strcat(", "sprintf(", "gets(", "vsprintf("] {
            if has_call_token(code, banned) {
                return Some("rule:c11_banned_unsafe_api");
            }
        }
    }
    if matches!(lang, "js" | "ts")
        && (has_call_token(code, "document.write(") || has_call_token(code, "eval("))
    {
        return Some("rule:js_unsafe_sink");
    }
    None
}

fn scan_secrets_and_env(graph: &mut HyperGraph, file_key: &str, lang: &str, src: &str) {
    let is_fixture = file_key.contains("sec_scan.prpl")
        || file_key.contains("repo_index/")
        || file_key.contains("prpl-constants/src/security.rs");
    for (idx, line) in src.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
            continue;
        }
        if !is_fixture {
            if let Some(rule) = detect_secret_rule(line) {
                graph.add_edge(
                    &[
                        EDGE_IDX_SECURITY,
                        file_key,
                        rule,
                        &format!("line:{line_no}"),
                    ],
                    1,
                    0,
                );
            }
            let code = strip_quoted_strings(trimmed);
            if let Some(rule) = detect_unsafe_sink_rule(lang, &code) {
                graph.add_edge(
                    &[
                        EDGE_IDX_SECURITY,
                        file_key,
                        rule,
                        &format!("line:{line_no}"),
                    ],
                    1,
                    0,
                );
            }
        }
        if line.contains("std::env::var(\"") || line.contains("getenv(\"") {
            graph.add_edge(
                &[EDGE_IDX_ENV_READ, file_key, &format!("line:{line_no}")],
                1,
                0,
            );
        }
    }
}

fn detect_lang(rel: &str) -> &'static str {
    match Path::new(rel).extension().and_then(|e| e.to_str()) {
        Some("rs") => "rust",
        Some("prpl") => "prpl",
        Some("c" | "h") => "c11",
        Some("js" | "mjs" | "cjs") => "js",
        Some("ts" | "tsx") => "ts",
        Some("py") => "python",
        Some("sh") => "shell",
        Some("md") => "md",
        Some("toml") => "toml",
        Some("smt2" | "qnt" | "opt") => "formal",
        _ => "other",
    }
}

fn is_code_lang(lang: &str) -> bool {
    matches!(
        lang,
        "rust" | "prpl" | "c11" | "js" | "ts" | "python" | "shell"
    )
}

fn is_brace_lang(lang: &str) -> bool {
    matches!(lang, "rust" | "c11" | "js" | "ts")
}

fn detect_unit(rel: &str) -> String {
    let mut parts = rel.split('/');
    match (parts.next(), parts.next()) {
        (Some("crates"), Some(krate)) => format!("crate:{krate}"),
        (Some(top), _) => format!("dir:{top}"),
        _ => "dir:root".to_string(),
    }
}

fn index_python_metrics(
    graph: &mut HyperGraph,
    vectors: &mut Vec<NodeVectorRecord>,
    ctx: &FileCtx<'_>,
    src: &str,
) {
    let mut cur: Option<(ActiveFn, usize)> = None;
    for raw_line in src.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw_line.len() - raw_line.trim_start_matches([' ', '\t']).len();
        if let Some((ref active, def_indent)) = cur
            && indent <= def_indent
        {
            emit_fn_edge(graph, vectors, ctx, active);
            cur = None;
        }
        if let Some(rest) = trimmed
            .strip_prefix("def ")
            .or_else(|| trimmed.strip_prefix("async def "))
            && let Some(name) = rest.split(['(', ' ']).next()
            && !name.is_empty()
        {
            if let Some((ref active, _)) = cur {
                emit_fn_edge(graph, vectors, ctx, active);
            }
            cur = Some((
                ActiveFn {
                    name: name.to_string(),
                    code_lines: 1,
                    cc: 1,
                    entry_depth: indent,
                    cf_depth: 0,
                    max_nest: 0,
                    cf_stack: Vec::new(),
                    body_lines: vec![trimmed.to_string()],
                },
                indent,
            ));
            continue;
        }
        if let Some((ref mut active, def_indent)) = cur {
            active.code_lines += 1;
            active.body_lines.push(trimmed.to_string());
            let rel_nest = indent.saturating_sub(def_indent) / 4;
            if rel_nest > active.max_nest {
                active.max_nest = rel_nest;
            }
            for kw in ["if ", "elif ", "for ", "while ", "except", " and ", " or "] {
                active.cc += trimmed.matches(kw).count() as u64;
            }
        }
    }
    if let Some((ref active, _)) = cur {
        emit_fn_edge(graph, vectors, ctx, active);
    }
}

fn extract_rust_fn(trimmed: &str) -> Option<String> {
    if !trimmed.starts_with("fn ") && !trimmed.contains(" fn ") {
        return None;
    }
    let name = trimmed.split("fn ").nth(1)?.split(['(', '<', ' ']).next()?;
    (!name.is_empty()).then(|| name.to_string())
}

fn extract_js_fn(trimmed: &str) -> Option<String> {
    if trimmed.starts_with("function ") || trimmed.contains(" function ") {
        let name = trimmed
            .split("function ")
            .nth(1)?
            .split(['(', ' '])
            .next()?;
        if !name.is_empty() {
            return Some(name.to_string());
        }
    }
    let rest = trimmed
        .strip_prefix("export const ")
        .or_else(|| trimmed.strip_prefix("const "))
        .or_else(|| trimmed.strip_prefix("let "))?;
    if !rest.contains("=>") {
        return None;
    }
    let name = rest.split([' ', '=']).next()?;
    (!name.is_empty()).then(|| name.to_string())
}

fn extract_c_fn(trimmed: &str) -> Option<String> {
    let skip = [
        "if ", "if(", "for ", "for(", "while ", "while(", "switch ", "switch(", "else", "#",
        "return ", "return(",
    ];
    if !trimmed.contains('(')
        || !trimmed.contains('{')
        || skip.iter().any(|p| trimmed.starts_with(p))
    {
        return None;
    }
    let before_brace = trimmed.split('{').next()?.trim();
    if !before_brace.ends_with(')') {
        return None;
    }
    let before = before_brace.split('(').next()?.trim();
    let name = before.split_whitespace().last()?.trim_start_matches('*');
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then(|| name.to_string())
}

fn extract_fn_name(lang: &str, trimmed: &str) -> Option<String> {
    match lang {
        "rust" => extract_rust_fn(trimmed),
        "js" | "ts" => extract_js_fn(trimmed),
        "c11" => extract_c_fn(trimmed),
        _ => None,
    }
}

fn count_branch_tokens(line: &str) -> u64 {
    let mut count = 0u64;
    for kw in ["if ", "while ", "for ", "match ", "&&", "||"] {
        count += line.matches(kw).count() as u64;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_quoted_strings_and_control_flow_nesting_boundaries() {
        assert_eq!(
            strip_quoted_strings("let a = \"hi\\\"x\"; let c = 'z'; let e = '\\n';"),
            "let a = ; let c = ; let e = ;"
        );
        // Short trailing quote without closing char must not panic or skip out of bounds.
        assert_eq!(strip_quoted_strings("a 'x"), "a 'x");
        assert!(is_control_flow_header("} else {"));
        assert!(!is_control_flow_header("let x = } else "));

        let mut active = ActiveFn {
            name: "f".to_owned(),
            code_lines: 0,
            cc: 1,
            entry_depth: 0,
            cf_depth: 0,
            max_nest: 0,
            cf_stack: Vec::new(),
            body_lines: Vec::new(),
        };
        // opens == 0 must not push; opens == 1 pushes; new_depth == d pops.
        update_control_flow_nesting(&mut active, "if x", 1, 1, 0);
        assert_eq!(active.max_nest, 0);
        update_control_flow_nesting(&mut active, "if x {", 1, 2, 1);
        assert_eq!(active.max_nest, 1);
        update_control_flow_nesting(&mut active, "}", 2, 1, 0);
        assert_eq!(active.cf_depth, 0);
    }

    #[test]
    fn language_helpers_extractors_and_python_metrics_boundaries() {
        assert!(!is_brace_lang("python"));
        assert!(is_brace_lang("rust"));
        assert_eq!(detect_unit("crates/foo/src/lib.rs"), "crate:foo");
        assert_eq!(detect_unit("scripts/a.py"), "dir:scripts");

        assert_eq!(
            extract_rust_fn("pub fn alpha<T>() {}"),
            Some("alpha".to_owned())
        );
        assert_eq!(extract_rust_fn("let x = 1;"), None);
        assert_eq!(
            extract_js_fn("export const go = () => 1;"),
            Some("go".to_owned())
        );
        assert_eq!(extract_js_fn("const not_fn = 42;"), None);
        assert_eq!(extract_c_fn("int add(int a) {"), Some("add".to_owned()));
        assert_eq!(extract_c_fn("if (x) {"), None);

        let py = "def f(x):\n    if x:\n        return 1\nasync def g():\n    return 2\n";
        let mut graph = HyperGraph::new();
        let mut vecs = Vec::new();
        let ctx = FileCtx {
            rel: "scripts/m.py",
            file_key: "file:scripts/m.py",
            lang: "python",
            unit: "dir:scripts",
        };
        index_python_metrics(&mut graph, &mut vecs, &ctx, py);
        assert_eq!(vecs.len(), 2);
    }
}
