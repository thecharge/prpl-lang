//! Token-aware Rust AST and C11 lock-I/O indexer for hypergraph regression gates.
//!
//! Emits incremental `idx:ir_match` (Gate #1), `idx:test_spawn` (Gate #7a), and
//! `idx:c11_lock_io` (Gate #7b) hyperedges with zero external parser dependencies.

use crate::graph::HyperGraph;
use prpl_constants::graph::{
    C11_BLOCKING_IO_CALLS, EDGE_IDX_C11_LOCK_IO, EDGE_IDX_IR_MATCH, EDGE_IDX_TEST_SPAWN,
    IR_MATCH_ENUMS as IR_ENUMS,
};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokKind {
    Ident(String),
    Literal,
    FatArrow,
    ColonColon,
    Punct(char),
}

#[derive(Debug, Clone)]
struct Tok {
    kind: TokKind,
    line: usize,
}

/// Index Rust IR matches, test subprocess `.spawn()` sites, and C11 mutex-held blocking I/O.
pub(super) fn index_file(graph: &mut HyperGraph, rel: &str, file_key: &str, bytes: &[u8]) {
    let ext = Path::new(rel).extension().and_then(|e| e.to_str());
    if matches!(ext, Some("rs")) {
        let src = String::from_utf8_lossy(bytes);
        if is_test_rust_path(rel) {
            index_rust_test_spawns(graph, file_key, &src);
        } else {
            index_rust_ir_matches(graph, file_key, &src);
        }
    } else if matches!(ext, Some("c" | "h")) && is_c11_runtime_path(rel) {
        let src = String::from_utf8_lossy(bytes);
        index_c11_lock_blocking_io(graph, file_key, &src);
    }
}

fn is_test_rust_path(rel: &str) -> bool {
    rel.starts_with("tests/")
        || rel.contains("/tests/")
        || rel.ends_with("_test.rs")
        || rel.ends_with("_tests.rs")
}

fn is_c11_runtime_path(rel: &str) -> bool {
    rel.starts_with("c_src/") || rel.contains("/c_src/") || rel.starts_with("runtime/c11/")
}

fn index_rust_ir_matches(graph: &mut HyperGraph, file_key: &str, src: &str) {
    let prod = strip_cfg_test_tail(src);
    let toks = tokenize(prod);
    for i in 0..toks.len() {
        if matches!(&toks[i].kind, TokKind::Ident(s) if s == "match")
            && let Some(open) = find_match_body_open(&toks, i + 1)
            && let Some(close) = find_matching_brace(&toks, open)
        {
            analyze_match_block(graph, file_key, &toks[open + 1..close]);
        }
    }
}

fn strip_cfg_test_tail(src: &str) -> &str {
    let mut offset = 0;
    for line in src.split_inclusive('\n') {
        if line.trim() == "#[cfg(test)]" {
            return &src[..offset];
        }
        offset += line.len();
    }
    src
}

fn find_match_body_open(toks: &[Tok], start: usize) -> Option<usize> {
    let (mut paren, mut bracket) = (0usize, 0usize);
    for (off, tok) in toks[start..].iter().enumerate() {
        match tok.kind {
            TokKind::Punct('(') => paren += 1,
            TokKind::Punct(')') => paren = paren.saturating_sub(1),
            TokKind::Punct('[') => bracket += 1,
            TokKind::Punct(']') => bracket = bracket.saturating_sub(1),
            TokKind::Punct('{') if paren == 0 && bracket == 0 => return Some(start + off),
            TokKind::Punct(';') if paren == 0 && bracket == 0 => return None,
            _ => {}
        }
    }
    None
}

fn find_matching_brace(toks: &[Tok], open_idx: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (off, tok) in toks[open_idx..].iter().enumerate() {
        match tok.kind {
            TokKind::Punct('{') => depth += 1,
            TokKind::Punct('}') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(open_idx + off);
                }
            }
            _ => {}
        }
    }
    None
}

fn analyze_match_block(graph: &mut HyperGraph, file_key: &str, body: &[Tok]) {
    let arms = split_match_arms(body);
    let mut detected_enum: Option<&'static str> = None;
    let mut wildcard_info: Option<(usize, &'static str)> = None;
    for (pat, arm_body, arrow_line) in &arms {
        if detected_enum.is_none() {
            detected_enum = detect_ir_enum_in_pattern(pat);
        }
        if pat.len() == 1 && matches!(&pat[0].kind, TokKind::Ident(s) if s == "_") {
            wildcard_info = Some((*arrow_line, classify_wildcard_body(arm_body)));
        }
    }
    let Some(enum_name) = detected_enum else {
        return;
    };
    let (line, status) = wildcard_info.unwrap_or((arms.first().map_or(1, |a| a.2), "exhaustive"));
    let tag = format!("ir_match:{enum_name}:line:{line}:{status}");
    graph.add_edge(&[EDGE_IDX_IR_MATCH, file_key, &tag], 1, 0);
}

fn split_match_arms(body: &[Tok]) -> Vec<(&[Tok], &[Tok], usize)> {
    let mut arms = Vec::new();
    let mut i = 0;
    while i < body.len() {
        let Some(arrow_rel) = find_top_level_arrow(&body[i..]) else {
            break;
        };
        let arrow_idx = i + arrow_rel;
        let body_start = arrow_idx + 1;
        let (arm_end, next_i) = consume_arm_body(body, body_start);
        arms.push((
            &body[i..arrow_idx],
            &body[body_start..arm_end],
            body[arrow_idx].line,
        ));
        i = next_i;
    }
    arms
}

fn find_top_level_arrow(slice: &[Tok]) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, tok) in slice.iter().enumerate() {
        match tok.kind {
            TokKind::Punct('{' | '(' | '[') => depth += 1,
            TokKind::Punct('}' | ')' | ']') => depth = depth.saturating_sub(1),
            TokKind::FatArrow if depth == 0 => return Some(idx),
            _ => {}
        }
    }
    None
}

fn consume_arm_body(body: &[Tok], start: usize) -> (usize, usize) {
    if start >= body.len() {
        return (start, start);
    }
    if matches!(body[start].kind, TokKind::Punct('{'))
        && let Some(close) = find_matching_brace(body, start)
    {
        let next = close
            + 1
            + usize::from(matches!(
                body.get(close + 1).map(|t| &t.kind),
                Some(TokKind::Punct(','))
            ));
        return (close + 1, next);
    }
    let mut depth = 0usize;
    for (off, tok) in body[start..].iter().enumerate() {
        match tok.kind {
            TokKind::Punct('{' | '(' | '[') => depth += 1,
            TokKind::Punct('}' | ')' | ']') => depth = depth.saturating_sub(1),
            TokKind::Punct(',') if depth == 0 => return (start + off, start + off + 1),
            _ => {}
        }
    }
    (body.len(), body.len())
}

fn detect_ir_enum_in_pattern(pat: &[Tok]) -> Option<&'static str> {
    for win in pat.windows(2) {
        if let (TokKind::Ident(name), TokKind::ColonColon) = (&win[0].kind, &win[1].kind)
            && let Some(&matched) = IR_ENUMS.iter().find(|&&e| e == name.as_str())
        {
            return Some(matched);
        }
    }
    None
}

fn classify_wildcard_body(mut toks: &[Tok]) -> &'static str {
    while toks.len() >= 2
        && matches!(toks.first().map(|t| &t.kind), Some(TokKind::Punct('{')))
        && matches!(toks.last().map(|t| &t.kind), Some(TokKind::Punct('}')))
    {
        toks = &toks[1..toks.len() - 1];
    }
    if toks.is_empty() || is_unit_tuple(toks) {
        "silent_empty"
    } else if matches!(toks, [Tok { kind: TokKind::Ident(s), .. }] if s == "false") {
        "silent_false"
    } else if is_ok_unit(toks) {
        "silent_ok_unit"
    } else {
        "explicit"
    }
}

fn is_unit_tuple(toks: &[Tok]) -> bool {
    matches!(
        toks,
        [
            Tok {
                kind: TokKind::Punct('('),
                ..
            },
            Tok {
                kind: TokKind::Punct(')'),
                ..
            }
        ]
    )
}

fn is_ok_unit(toks: &[Tok]) -> bool {
    matches!(
        toks,
        [
            Tok { kind: TokKind::Ident(s), .. },
            Tok { kind: TokKind::Punct('('), .. },
            Tok { kind: TokKind::Punct('('), .. },
            Tok { kind: TokKind::Punct(')'), .. },
            Tok { kind: TokKind::Punct(')'), .. }
        ] if s == "Ok"
    )
}

fn index_rust_test_spawns(graph: &mut HyperGraph, file_key: &str, src: &str) {
    let toks = tokenize(src);
    for idx in 0..toks.len() {
        if idx + 3 < toks.len()
            && matches!(toks[idx].kind, TokKind::Punct('.'))
            && matches!(&toks[idx + 1].kind, TokKind::Ident(s) if s == "spawn")
            && matches!(toks[idx + 2].kind, TokKind::Punct('('))
            && matches!(toks[idx + 3].kind, TokKind::Punct(')'))
        {
            let line = toks[idx + 1].line;
            let lo = idx.saturating_sub(24);
            let hi = (idx + 24).min(toks.len());
            let guarded = toks[lo..hi].iter().any(|t| {
                t.line.abs_diff(line) <= 3
                    && matches!(&t.kind, TokKind::Ident(s) if s == "ChildGuard")
            });
            let status = if guarded { "guarded" } else { "unguarded" };
            let tag = format!("test_spawn:line:{line}:{status}");
            graph.add_edge(&[EDGE_IDX_TEST_SPAWN, file_key, &tag], 1, 0);
        }
    }
}

fn index_c11_lock_blocking_io(graph: &mut HyperGraph, file_key: &str, src: &str) {
    let toks = tokenize(src);
    let (mut lock_depth, mut brace_depth) = (0usize, 0usize);
    for idx in 0..toks.len() {
        match &toks[idx].kind {
            TokKind::Punct('{') => brace_depth += 1,
            TokKind::Punct('}') => {
                brace_depth = brace_depth.saturating_sub(1);
                if brace_depth == 0 {
                    lock_depth = 0;
                }
            }
            TokKind::Ident(name)
                if matches!(
                    toks.get(idx + 1).map(|t| &t.kind),
                    Some(TokKind::Punct('('))
                ) =>
            {
                if name == "pthread_mutex_lock" {
                    lock_depth += 1;
                } else if name == "pthread_mutex_unlock" {
                    lock_depth = lock_depth.saturating_sub(1);
                } else if lock_depth > 0 && C11_BLOCKING_IO_CALLS.contains(&name.as_str()) {
                    let tag = format!("c11_lock_io:{name}:line:{}", toks[idx].line);
                    graph.add_edge(&[EDGE_IDX_C11_LOCK_IO, file_key, &tag], 1, 0);
                }
            }
            _ => {}
        }
    }
}

fn tokenize(src: &str) -> Vec<Tok> {
    let bytes = src.as_bytes();
    let (mut toks, mut i, mut line) = (Vec::new(), 0usize, 1usize);
    while i < bytes.len() {
        if let Some(next_i) = skip_trivia(bytes, i, &mut line) {
            i = next_i;
            continue;
        }
        let start_line = line;
        if let Some(next_i) = skip_literal(bytes, i, &mut line) {
            toks.push(Tok {
                kind: TokKind::Literal,
                line: start_line,
            });
            i = next_i;
            continue;
        }
        let b = bytes[i];
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            toks.push(Tok {
                kind: TokKind::Ident(String::from_utf8_lossy(&bytes[start..i]).into_owned()),
                line,
            });
            continue;
        }
        let (kind, adv) = lex_punct(bytes, i);
        toks.push(Tok { kind, line });
        i += adv;
    }
    toks
}

fn skip_trivia(bytes: &[u8], i: usize, line: &mut usize) -> Option<usize> {
    let b = bytes[i];
    let next = bytes.get(i + 1).copied();
    if b == b'\n' {
        *line += 1;
        Some(i + 1)
    } else if b.is_ascii_whitespace() {
        Some(i + 1)
    } else if (b, next) == (b'/', Some(b'/')) {
        Some(skip_until_nl(bytes, i + 2))
    } else if (b, next) == (b'/', Some(b'*')) {
        Some(skip_block_comment(bytes, i + 2, line))
    } else {
        None
    }
}

fn skip_literal(bytes: &[u8], i: usize, line: &mut usize) -> Option<usize> {
    let b = bytes[i];
    let next = bytes.get(i + 1).copied();
    if b == b'"' {
        Some(skip_quoted(bytes, i + 1, b'"', line))
    } else if (b, next) == (b'b', Some(b'"')) {
        Some(skip_quoted(bytes, i + 2, b'"', line))
    } else if is_raw_string_start(bytes, i) {
        Some(skip_raw_string(bytes, i, line))
    } else if b == b'\'' && is_char_literal(bytes, i) {
        Some(skip_quoted(bytes, i + 1, b'\'', line))
    } else {
        None
    }
}

fn lex_punct(bytes: &[u8], i: usize) -> (TokKind, usize) {
    match (bytes[i], bytes.get(i + 1).copied()) {
        (b'=', Some(b'>')) => (TokKind::FatArrow, 2),
        (b':', Some(b':')) => (TokKind::ColonColon, 2),
        (b, _) => (TokKind::Punct(b as char), 1),
    }
}

fn skip_until_nl(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

fn skip_block_comment(bytes: &[u8], mut i: usize, line: &mut usize) -> usize {
    let mut depth = 1usize;
    while i < bytes.len() && depth > 0 {
        if bytes[i] == b'\n' {
            *line += 1;
            i += 1;
        } else if bytes.get(i..i + 2) == Some(b"/*") {
            depth += 1;
            i += 2;
        } else if bytes.get(i..i + 2) == Some(b"*/") {
            depth -= 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    i
}

fn skip_quoted(bytes: &[u8], mut i: usize, quote: u8, line: &mut usize) -> usize {
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if bytes[i] == b'\n' {
            *line += 1;
            if quote == b'\'' {
                return i + 1;
            }
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    i
}

fn is_raw_string_start(bytes: &[u8], i: usize) -> bool {
    let mut j = i + usize::from(bytes.get(i) == Some(&b'b'));
    if bytes.get(j) != Some(&b'r') {
        return false;
    }
    j += 1;
    while bytes.get(j) == Some(&b'#') {
        j += 1;
    }
    bytes.get(j) == Some(&b'"')
}

fn skip_raw_string(bytes: &[u8], mut i: usize, line: &mut usize) -> usize {
    i += usize::from(bytes.get(i) == Some(&b'b')) + 1;
    let mut hashes = 0usize;
    while bytes.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            *line += 1;
        }
        if bytes[i] == b'"' && bytes[i + 1..].iter().take(hashes).all(|&c| c == b'#') {
            return i + 1 + hashes;
        }
        i += 1;
    }
    i
}

fn is_char_literal(bytes: &[u8], i: usize) -> bool {
    i + 2 < bytes.len() && (bytes[i + 1] == b'\\' || bytes[i + 2] == b'\'')
}

#[cfg(test)]
#[path = "rust_ast_tests.rs"]
mod tests;
