//! C11 preprocessor and embedded-safety indexer for Gate #5 (`Task 3.7`).
//!
//! Emits `idx:c11_ifdef` and `idx:c11_embed_hazard` (unchecked allocation after stub `setjmp`,
//! missing `prpl_scope_end` rewind, excluded `math.*` / packed `i8[]` usage) and enforces a
//! fresh `run:embedded_chip` ASan/UBSan + `nm -u` receipt matching the active closure digest.

use super::{GateViolation, err_io};
use crate::graph::HyperGraph;
use crate::sqlite_store::{QueryFactory, SqliteHyperGraph};
use std::io;
use std::path::Path;

pub use prpl_constants::graph::{
    EDGE_IDX_C11_EMBED_HAZARD, EDGE_IDX_C11_IFDEF, EDGE_RUN_EMBEDDED_CHIP,
};

const EXCLUDED_MATH_CALLS: &[&str] = &[
    "sin(", "cos(", "tan(", "asin(", "acos(", "atan(", "atan2(", "pow(", "exp(", "log(", "log10(",
    "sqrt(", "cbrt(", "hypot(",
];

const ALLOC_CALLS: &[&str] = &[
    "malloc(",
    "calloc(",
    "realloc(",
    "prpl_arena_alloc(",
    "prpl_slab_alloc(",
];

/// Index a C11 runtime file for `#ifdef` guards and embedded safety hazards.
pub(super) fn index_file(graph: &mut HyperGraph, rel: &str, file_key: &str, bytes: &[u8]) {
    if !is_c11_runtime_file(rel) {
        return;
    }
    let src = String::from_utf8_lossy(bytes);
    let is_embedded_file = Path::new(rel)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("embedded"));
    scan_c11_embedded(graph, file_key, &src, is_embedded_file);
}

fn is_c11_runtime_file(rel: &str) -> bool {
    let ext = Path::new(rel).extension().and_then(|e| e.to_str());
    matches!(ext, Some("c" | "h"))
        && (rel.starts_with("runtime/c11/")
            || rel.starts_with("crates/prpl-backend-c11/c_src/")
            || rel.contains("/c_src/"))
}

struct PpFrame {
    embedded_branch: bool,
    no_float_branch: bool,
}

fn scan_c11_embedded(graph: &mut HyperGraph, file_key: &str, src: &str, is_embedded_file: bool) {
    let lines: Vec<&str> = src.lines().collect();
    let mut stack: Vec<PpFrame> = Vec::new();
    let mut saw_stub_setjmp = false;

    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.starts_with('#') {
            handle_pp_directive(
                graph,
                file_key,
                trimmed,
                idx + 1,
                &mut stack,
                &mut saw_stub_setjmp,
            );
            continue;
        }
        if is_comment_line(trimmed) {
            continue;
        }
        let in_embedded = is_embedded_file || stack.iter().any(|f| f.embedded_branch);
        let in_no_float = is_embedded_file || stack.iter().any(|f| f.no_float_branch);
        if in_embedded {
            check_embedded_line(
                graph,
                file_key,
                &lines,
                idx,
                in_no_float,
                &mut saw_stub_setjmp,
            );
        }
    }

    let has_positive_embedded = stack.iter().any(|f| f.embedded_branch)
        || src.contains("#ifdef PRPL_EMBEDDED")
        || src.contains("#if defined(PRPL_EMBEDDED");
    if is_embedded_file || has_positive_embedded {
        check_unmatched_scope_begin(graph, file_key, &lines);
    }
}

fn is_comment_line(trimmed: &str) -> bool {
    trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*')
}

fn check_embedded_line(
    graph: &mut HyperGraph,
    file_key: &str,
    lines: &[&str],
    idx: usize,
    in_no_float: bool,
    saw_stub_setjmp: &mut bool,
) {
    let trimmed = lines[idx].trim();
    let line_no = idx + 1;
    if is_stub_setjmp_line(trimmed) {
        *saw_stub_setjmp = true;
    }
    if *saw_stub_setjmp && has_unchecked_alloc(lines, idx) {
        let tag = format!("embed_hazard:unchecked_alloc_after_stub_setjmp:line:{line_no}");
        graph.add_edge(&[EDGE_IDX_C11_EMBED_HAZARD, file_key, &tag], 1, 0);
    }
    if in_no_float && calls_excluded_math(trimmed) {
        let tag = format!("embed_hazard:excluded_math_call:line:{line_no}");
        graph.add_edge(&[EDGE_IDX_C11_EMBED_HAZARD, file_key, &tag], 1, 0);
    }
    if is_packed_i8_array_hazard(trimmed) {
        let tag = format!("embed_hazard:packed_i8_array:line:{line_no}");
        graph.add_edge(&[EDGE_IDX_C11_EMBED_HAZARD, file_key, &tag], 1, 0);
    }
}

fn handle_pp_directive(
    graph: &mut HyperGraph,
    file_key: &str,
    trimmed: &str,
    line_no: usize,
    stack: &mut Vec<PpFrame>,
    saw_stub_setjmp: &mut bool,
) {
    if trimmed.starts_with("#define") && trimmed.contains("setjmp") && trimmed.contains('0') {
        *saw_stub_setjmp = true;
        return;
    }
    if trimmed.starts_with("#ifdef")
        || trimmed.starts_with("#ifndef")
        || trimmed.starts_with("#if ")
    {
        if trimmed.contains("PRPL_EMBEDDED") || trimmed.contains("PRPL_WASM") {
            let guard = trimmed
                .split_whitespace()
                .nth(1)
                .unwrap_or("expr")
                .trim_matches(|c| c == '(' || c == ')');
            let tag = format!("ifdef:{guard}:line:{line_no}");
            graph.add_edge(&[EDGE_IDX_C11_IFDEF, file_key, &tag], 1, 0);
        }
        let embedded_branch = is_positive_embedded_guard(trimmed);
        let no_float_branch = is_positive_no_float_guard(trimmed);
        stack.push(PpFrame {
            embedded_branch,
            no_float_branch,
        });
    } else if trimmed.starts_with("#else") {
        if let Some(top) = stack.last_mut() {
            top.embedded_branch = !top.embedded_branch;
            top.no_float_branch = !top.no_float_branch;
        }
    } else if trimmed.starts_with("#elif") {
        if let Some(top) = stack.last_mut() {
            top.embedded_branch = is_positive_embedded_guard(trimmed);
            top.no_float_branch = is_positive_no_float_guard(trimmed);
        }
    } else if trimmed.starts_with("#endif") {
        stack.pop();
    }
}

fn is_positive_embedded_guard(dir: &str) -> bool {
    if dir.starts_with("#ifndef") || dir.contains("!defined(PRPL_EMBEDDED") {
        return false;
    }
    dir.contains("PRPL_EMBEDDED")
}

fn is_positive_no_float_guard(dir: &str) -> bool {
    if dir.starts_with("#ifndef") || dir.contains("!defined(PRPL_EMBEDDED_NO_FLOAT") {
        return false;
    }
    dir.contains("PRPL_EMBEDDED_NO_FLOAT")
}

fn is_stub_setjmp_line(line: &str) -> bool {
    line.contains("prpl_emb_setjmp") && line.contains("return 0")
}

fn has_unchecked_alloc(lines: &[&str], idx: usize) -> bool {
    let line = lines[idx].trim();
    if !ALLOC_CALLS.iter().any(|call| line.contains(call)) {
        return false;
    }
    // Check if any of the next 4 lines checks for NULL / `!ptr`.
    let hi = (idx + 5).min(lines.len());
    let checked = lines[idx + 1..hi].iter().any(|next| {
        let t = next.trim();
        t.contains("NULL") || t.contains("if (!") || t.contains("== 0") || t.contains("prpl_trap")
    });
    !checked
}

fn calls_excluded_math(line: &str) -> bool {
    EXCLUDED_MATH_CALLS.iter().any(|call| {
        if let Some(pos) = line.find(call) {
            pos == 0
                || !line.as_bytes()[pos - 1].is_ascii_alphanumeric()
                    && line.as_bytes()[pos - 1] != b'_'
        } else {
            false
        }
    })
}

fn is_packed_i8_array_hazard(line: &str) -> bool {
    (line.contains("__attribute__((packed))") && (line.contains("int8_t") || line.contains("i8[")))
        || line.contains("prpl_packed_i8_unsafe")
}

fn check_unmatched_scope_begin(graph: &mut HyperGraph, file_key: &str, lines: &[&str]) {
    let mut brace_depth = 0usize;
    let mut fn_has_scope_begin: Option<usize> = None;
    let mut fn_has_scope_end = false;

    for (idx, raw) in lines.iter().enumerate() {
        let line = raw.split("//").next().unwrap_or(raw).trim();
        if line.is_empty() {
            continue;
        }
        let prev_depth = brace_depth;
        for b in line.bytes() {
            if b == b'{' {
                brace_depth += 1;
            } else if b == b'}' {
                brace_depth = brace_depth.saturating_sub(1);
            }
        }
        if brace_depth > 0 && line.contains("prpl_scope_begin(&") {
            fn_has_scope_begin.get_or_insert(idx + 1);
        }
        if brace_depth > 0 && line.contains("prpl_scope_end(") {
            fn_has_scope_end = true;
        }
        if prev_depth > 0 && brace_depth == 0 {
            if let Some(begin_line) = fn_has_scope_begin
                && !fn_has_scope_end
            {
                let tag = format!("embed_hazard:missing_scope_end_rewind:line:{begin_line}");
                graph.add_edge(&[EDGE_IDX_C11_EMBED_HAZARD, file_key, &tag], 1, 0);
            }
            fn_has_scope_begin = None;
            fn_has_scope_end = false;
        }
    }
}

/// Record a fresh `run:embedded_chip` ASan/UBSan + `nm -u` receipt into `store`.
pub fn record_embedded_chip_run(
    store: &SqliteHyperGraph,
    closure_digest: &str,
    sanitizers: &str,
    nm_u_status: &str,
    elapsed_ns: u64,
) -> io::Result<String> {
    store
        .record_edge(
            &[
                EDGE_RUN_EMBEDDED_CHIP,
                &format!("closure:{closure_digest}"),
                &format!("sanitizers:{sanitizers}"),
                &format!("nm_u:{nm_u_status}"),
            ],
            1,
            elapsed_ns,
        )
        .map_err(err_io)
}

/// Gate #5: fail closed on embedded C11 hazards and missing/stale `run:embedded_chip` receipts.
pub fn gate_embedded_parity_and_safety(
    store: &SqliteHyperGraph,
    expected_closure_digest: Option<&str>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(
            rusqlite::params![EDGE_IDX_C11_EMBED_HAZARD.as_bytes()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .map_err(err_io)?;
    for row in rows {
        let (fkey, tag) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        violations.push(GateViolation {
            rule: "c11_embed_hazard".to_string(),
            subject: rel.to_string(),
            detail: format!("embedded C11 safety hazard ({tag})"),
        });
    }

    if let Some(expected_digest) = expected_closure_digest {
        verify_embedded_chip_receipt(store, expected_digest, violations)?;
    }
    Ok(())
}

fn verify_embedded_chip_receipt(
    store: &SqliteHyperGraph,
    expected_digest: &str,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_THREE_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_RUN_EMBEDDED_CHIP.as_bytes()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(err_io)?;

    let expected_closure = format!("closure:{expected_digest}");
    let mut matched = false;
    for row in rows {
        let (closure, san, nm_u) = row.map_err(err_io)?;
        if closure == expected_closure
            && san.contains("asan")
            && san.contains("ubsan")
            && nm_u == "nm_u:clean"
        {
            matched = true;
            break;
        }
    }
    if !matched {
        violations.push(GateViolation {
            rule: "embedded_chip_receipt".to_string(),
            subject: expected_closure,
            detail: "missing fresh run:embedded_chip ASan/UBSan + nm -u clean receipt matching closure digest".to_string(),
        });
    }
    Ok(())
}
