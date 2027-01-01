#!/usr/bin/env python3
"""External PRPL hypergraph adapter for quadratic loops, lock-held loops, leaks, and consistency."""

from __future__ import annotations

import json
import pathlib
import re
import sys
from collections.abc import Iterable
from dataclasses import dataclass

BRACE_EXTS = frozenset({".rs", ".c", ".h", ".go", ".js", ".ts", ".qml", ".blood", ".prpl"})

FN_PATTERNS = (
    re.compile(r"^\s*(?:(?:pub|priv|async|unsafe|extern|export|static|inline)\s+)*fn\s+([A-Za-z_][A-Za-z0-9_]*)"),
    re.compile(r"^\s*(?:async\s+)?def\s+([A-Za-z_][A-Za-z0-9_]*)\s*\("),
    re.compile(r"^\s*func\s+(?:\([^)]*\)\s*)?([A-Za-z_][A-Za-z0-9_]*)\s*\("),
    re.compile(r"^\s*(?:export\s+)?(?:async\s+)?function\s+([A-Za-z_][A-Za-z0-9_]*)\s*\("),
    re.compile(r"^\s*(?:function\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*\(\)\s*\{"),
    re.compile(r"^\s*(?:static\s+|inline\s+)?[A-Za-z_][A-Za-z0-9_\s\*]*\b([A-Za-z_][A-Za-z0-9_]*)\s*\([^;]*\)\s*\{"),
)
NON_FN_NAMES = frozenset({"if", "for", "while", "switch", "catch", "match", "loop", "else", "return"})

LOOP_HEADER_RE = re.compile(r"\b(?:for|while|until)\b|\bloop\s*\{")
SHELL_LOOP_START_RE = re.compile(r"\b(?:for|while|until)\b.*\bdo\b|^\s*do\b")
SHELL_LOOP_END_RE = re.compile(r"(?:^\s*|;\s*)done(?:\s*[|<>;&)]|\s*$)")
SHELL_COMMENT_RE = re.compile(r"(?:^|\s)#")

QUAD_CALL_RULES: tuple[tuple[re.Pattern[str], str, int], ...] = (
    (re.compile(r"\.\s*(keys_cloned|values_cloned)\s*\("), "keys_cloned", 100),
    (re.compile(r"\b(deepcopy)\s*\("), "deepcopy", 100),
    (re.compile(r"\.\s*(remove)\s*\(\s*0\s*\)"), "remove(0)", 100),
    (re.compile(r"\.\s*(shift)\s*\(\s*\)"), "shift()", 100),
    (re.compile(r"\.\s*(splice)\s*\(\s*0\s*,"), "splice(0,...)", 100),
    (re.compile(r"\b(sorted)\s*\(|\.\s*(sort|sort_by|sort_unstable)\s*\("), "sort", 90),
    (re.compile(r"\b(re\.compile|Regex::new|RegExp)\s*\("), "regex_compile", 90),
    (re.compile(r"\.\s*(indexOf|includes|contains|contains_key_linear|position|find)\s*\("), "linear_scan", 80),
    (re.compile(r"\b(strstr|strchr|memchr)\s*\("), "c_linear_scan", 80),
    (re.compile(r"\.\s*(clone|to_vec|to_owned|slice)\s*\("), "loop_clone", 60),
    (re.compile(r"\b(malloc|calloc|realloc|strdup)\s*\("), "loop_alloc", 60),
    (re.compile(r"\$\(\s*([A-Za-z_][A-Za-z0-9_./-]*)?|(?:Command::new|subprocess\.(?:run|Popen|check_output)|popen|system)\s*\("), "loop_subshell", 70),
)

GROWTH_METHOD_RE = re.compile(
    r"\b(?:self\.|this\.|[A-Za-z_][A-Za-z0-9_]*->)?"
    r"([A-Za-z_][A-Za-z0-9_]*)\s*\.\s*"
    r"(push|push_back|insert|append|put|set|add|emplace_back|extend)\s*\("
)
GROWTH_INDEX_RE = re.compile(
    r"\b(?:self\.|this\.)([A-Za-z_][A-Za-z0-9_]*)\s*\[[^\]]+\]\s*="
)
STATEFUL_COLLECTION_HINTS = (
    "cache", "session", "stream", "entry", "entries", "bucket", "queue",
    "history", "pending", "retired", "record", "event", "buffer", "pool",
    "table", "registry", "store", "items", "clients", "conns", "tasks",
    "metrics", "logs", "seen", "active", "map", "vec", "list", "set",
)
EVICT_OR_BOUND_RE = re.compile(
    r"\b(?:remove|pop|pop_front|pop_back|evict|compact|clear|retain|truncate|"
    r"delete|erase|prune|expire|drain|shrink|gc|sweep|"
    r"max_len|max_size|max_entries|max_items|max_cap|capacity|limit)\b"
)

STATE_MUTATION_RE = re.compile(
    r"(?:"
    r"\b(?:[A-Za-z_][A-Za-z0-9_]*(?:\.|->))?"
    r"(last_seen|ttl|expires|expiry|touched|updated_at|accessed|"
    r"cache|state|count|hits|refcount|active|session_state)\b"
    r"\s*(?:\+=|-=|=|\.\s*(?:insert|push|set|put)\s*\()"
    r"|"
    r"\b(take_live_session|touch_session|refresh_session|mark_active|bump_ttl|update_last_seen)\s*\("
    r")"
)
VALIDATION_CHECK_RE = re.compile(
    r"\b(?:if|unless|match|guard)\b.*(?:"
    r"valid|invalid|auth|token|header|origin|method|proto|version|"
    r"permission|allowed|accept|content_type|csrf|signature|verify|"
    r"unauthorized|forbidden"
    r")",
    re.IGNORECASE,
)
EARLY_RETURN_RE = re.compile(
    r"\b(?:return\s+(?:Err|None|false|null|NULL|nil|-1|4\d\d|5\d\d|http|status|Response)|"
    r"raise\s+|throw\s+|bail!|ensure!|Err\()"
)

CALL_IDENT_RE = re.compile(r"(?:\b|\.)([A-Za-z_][A-Za-z0-9_]*)\s*\(")
CALL_STOPWORDS = frozenset(
    {
        "if", "for", "while", "until", "switch", "catch", "match", "loop", "else",
        "return", "sizeof", "typeof", "func", "Some", "None", "Ok", "Err", "len", "range",
        "enumerate", "zip", "min", "max", "abs", "str", "int", "float", "bool",
        "list", "dict", "set", "tuple", "print", "format", "println", "eprintln",
        "vec", "assert", "assert_eq", "debug_assert", "panic", "unwrap", "expect",
        "is_some", "is_none", "is_ok", "is_err", "is_empty", "iter", "into_iter",
        "iter_mut", "push", "pop", "insert", "get", "get_mut", "as_ref", "as_str",
        "into", "from", "new", "default", "clone", "to_string", "to_owned",
        "to_vec", "lock", "read", "write", "try_lock", "drop",
    }
)

LOCK_ACQUIRE_RE = re.compile(
    r"(?:"
    r"\.\s*(lock|write|try_lock|try_write|lock_mut|acquire)\s*\("
    r"|\b(pthread_mutex_lock|pthread_rwlock_wrlock|pthread_rwlock_rdlock|mtx_lock)\s*\("
    r"|\bwith\s+[^\n:]*\b(lock|mutex|rwlock)\b[^\n:]*:"
    r")",
    re.IGNORECASE,
)
LOCK_RELEASE_RE = re.compile(
    r"(?:"
    r"\b(?:drop|pthread_mutex_unlock|pthread_rwlock_unlock|mtx_unlock)\s*\("
    r"|\.\s*(?:unlock|release)\s*\("
    r")"
)
TEMP_LOCK_CHAIN_RE = re.compile(
    r"\.\s*(?:lock|write|try_lock|try_write|lock_mut)\s*\([^)]*\)"
    r"(?:\s*\.\s*(?:unwrap|expect)\s*\([^)]*\))?"
    r"\s*\.\s*[A-Za-z_][A-Za-z0-9_]*\s*\("
)


@dataclass
class FunctionSpan:
    """Tracked function name and body lines."""

    name: str
    start_line: int
    lines: list[tuple[int, str]]


def strip_comments(line: str, ext: str, in_block_comment: bool) -> tuple[str, bool]:
    """Remove comments from a source line while tracking /* ... */ state."""
    out = line
    if ext == ".py":
        hash_idx = out.find("#")
        return (out[:hash_idx] if hash_idx != -1 else out), False
    if ext == ".sh":
        comment_match = SHELL_COMMENT_RE.search(out)
        return (out[: comment_match.start()] if comment_match else out), False
    if in_block_comment:
        end = out.find("*/")
        if end == -1:
            return "", True
        out = out[end + 2 :]
        in_block_comment = False
    while "/*" in out:
        start = out.find("/*")
        end = out.find("*/", start + 2)
        if end == -1:
            out = out[:start]
            in_block_comment = True
            break
        out = out[:start] + " " + out[end + 2 :]
    slash_idx = out.find("//")
    if slash_idx != -1:
        out = out[:slash_idx]
    return out, in_block_comment


def detect_function_name(line: str) -> str | None:
    """Return function name if line starts a function definition."""
    for pat in FN_PATTERNS:
        match = pat.search(line)
        if match:
            name = match.group(1)
            if name not in NON_FN_NAMES:
                return name
    return None


def clean_lines(content: str, ext: str) -> list[tuple[int, str]]:
    """Return 1-indexed (line_no, comment_stripped_line) pairs."""
    result: list[tuple[int, str]] = []
    in_block = False
    for line_no, raw in enumerate(content.splitlines(), 1):
        cleaned, in_block = strip_comments(raw, ext, in_block)
        result.append((line_no, cleaned))
    return result


def scan_quad_loops(
    rel_path: str, ext: str, lines: list[tuple[int, str]]
) -> list[dict[str, object]]:
    """Detect quadratic hot-calls, clones, allocations, and scans inside loops."""
    edges: list[dict[str, object]] = []
    cur_fn = "<module>"
    brace_depth = 0
    loop_depths: list[int] = []

    for line_no, line in lines:
        stripped = line.strip()
        if not stripped:
            continue
        fn_name = detect_function_name(line)
        if fn_name:
            cur_fn = fn_name

        one_line_sh_loop = ext == ".sh" and is_single_line_shell_loop(stripped)
        if one_line_sh_loop:
            active_depth = len(loop_depths) + 1
        else:
            loop_depths, brace_depth = update_loop_stack(
                ext, line, stripped, loop_depths, brace_depth
            )
            active_depth = len(loop_depths)
        if not active_depth:
            continue

        depth_mult = min(active_depth, 3)
        for pat, label, base_weight in QUAD_CALL_RULES:
            match = pat.search(line)
            if match:
                callee = match.group(1) if match.lastindex and match.group(1) else label
                weight = base_weight * depth_mult
                edges.append(make_quad_edge(rel_path, cur_fn, line_no, callee, weight))
    return edges


def is_single_line_shell_loop(stripped: str) -> bool:
    """Return True when a shell line both opens and closes a loop in order."""
    start_match = SHELL_LOOP_START_RE.search(stripped)
    end_match = SHELL_LOOP_END_RE.search(stripped)
    return bool(start_match and end_match and start_match.start() < end_match.start())


def update_loop_stack(
    ext: str, line: str, stripped: str, loop_depths: list[int], brace_depth: int
) -> tuple[list[int], int]:
    """Update active loop nesting stack for brace, Python, or shell syntax."""
    if ext == ".py":
        indent = len(line) - len(line.lstrip(" \t"))
        while loop_depths and indent <= loop_depths[-1]:
            loop_depths.pop()
        if LOOP_HEADER_RE.search(stripped) and stripped.endswith(":"):
            loop_depths.append(indent)
        return loop_depths, brace_depth

    if ext == ".sh":
        if SHELL_LOOP_END_RE.search(stripped) and loop_depths:
            loop_depths.pop()
        if SHELL_LOOP_START_RE.search(stripped):
            loop_depths.append(len(loop_depths) + 1)
        return loop_depths, brace_depth

    opens = line.count("{")
    closes = line.count("}")
    if LOOP_HEADER_RE.search(stripped):
        loop_depths.append(brace_depth + max(opens, 1))
    brace_depth = max(0, brace_depth + opens - closes)
    while loop_depths and brace_depth < loop_depths[-1]:
        loop_depths.pop()
    return loop_depths, brace_depth


def is_stateful_collection(name: str) -> bool:
    """Return True if collection identifier looks like a stateful store/cache/list."""
    lower = name.lower()
    return any(hint in lower for hint in STATEFUL_COLLECTION_HINTS)


def scan_unbounded_growth(
    rel_path: str, lines: list[tuple[int, str]]
) -> list[dict[str, object]]:
    """Detect stateful collection growth without matching eviction, compaction, or bound."""
    full_text = "\n".join(text for _, text in lines)
    if EVICT_OR_BOUND_RE.search(full_text):
        return []

    edges: list[dict[str, object]] = []
    seen_targets: set[str] = set()
    cur_scope = "<module>"

    for line_no, line in lines:
        fn_name = detect_function_name(line)
        if fn_name:
            cur_scope = fn_name
        match = GROWTH_METHOD_RE.search(line)
        if match:
            target, op = match.group(1), match.group(2)
            if is_stateful_collection(target) and target not in seen_targets:
                seen_targets.add(target)
                edges.append(make_growth_edge(rel_path, cur_scope, line_no, target, op))
            continue
        idx_match = GROWTH_INDEX_RE.search(line)
        if idx_match:
            target = idx_match.group(1)
            if is_stateful_collection(target) and target not in seen_targets:
                seen_targets.add(target)
                edges.append(make_growth_edge(rel_path, cur_scope, line_no, target, "index_set"))
    return edges


def extract_functions(ext: str, lines: list[tuple[int, str]]) -> list[FunctionSpan]:
    """Group cleaned source lines into per-function spans."""
    spans: list[FunctionSpan] = []
    current: FunctionSpan | None = None
    fn_depth = 0
    brace_depth = 0

    for line_no, line in lines:
        stripped = line.strip()
        fn_name = detect_function_name(line)
        if fn_name:
            if current is not None:
                spans.append(current)
            current = FunctionSpan(name=fn_name, start_line=line_no, lines=[(line_no, line)])
            if ext == ".py":
                fn_depth = len(line) - len(line.lstrip(" \t"))
            else:
                fn_depth = brace_depth + max(line.count("{"), 1)
                brace_depth = max(0, brace_depth + line.count("{") - line.count("}"))
            continue

        if current is None:
            brace_depth = max(0, brace_depth + line.count("{") - line.count("}"))
            continue

        if ext == ".py":
            if stripped and (len(line) - len(line.lstrip(" \t"))) <= fn_depth:
                spans.append(current)
                current = None
            else:
                current.lines.append((line_no, line))
        else:
            current.lines.append((line_no, line))
            brace_depth = max(0, brace_depth + line.count("{") - line.count("}"))
            if brace_depth < fn_depth:
                spans.append(current)
                current = None

    if current is not None:
        spans.append(current)
    return spans


def scan_state_before_validate(
    rel_path: str, ext: str, lines: list[tuple[int, str]]
) -> list[dict[str, object]]:
    """Detect state/TTL/session mutation before an early-return validation check."""
    edges: list[dict[str, object]] = []
    for span in extract_functions(ext, lines):
        first_mut: tuple[int, str] | None = None
        for idx, (line_no, line) in enumerate(span.lines):
            if first_mut is None:
                mut = STATE_MUTATION_RE.search(line)
                if mut:
                    expr = mut.group(1) or mut.group(2) or "state"
                    first_mut = (line_no, expr)
                continue
            if VALIDATION_CHECK_RE.search(line):
                window = "\n".join(text for _, text in span.lines[idx : idx + 4])
                if EARLY_RETURN_RE.search(window):
                    edges.append(
                        make_state_edge(rel_path, span.name, first_mut[0], first_mut[1], line_no)
                    )
                    break
    return edges


def scan_nested_loop_calls(
    rel_path: str, ext: str, spans: list[FunctionSpan]
) -> list[dict[str, object]]:
    """Emit idx:fn_has_loop and idx:loop_call_target edges for 2-hop quadratic loop joins."""
    edges: list[dict[str, object]] = []
    for span in spans:
        brace_depth = 0
        loop_depths: list[int] = []
        first_loop_line: int | None = None
        seen_callees: set[str] = set()
        for line_no, line in span.lines[1:]:
            stripped = line.strip()
            if not stripped:
                continue
            loop_depths, brace_depth = update_loop_stack(
                ext, line, stripped, loop_depths, brace_depth
            )
            if not loop_depths:
                continue
            if first_loop_line is None:
                first_loop_line = line_no
                edges.append(make_fn_has_loop_edge(rel_path, span.name, first_loop_line))
            for match in CALL_IDENT_RE.finditer(line):
                callee = match.group(1)
                if callee not in CALL_STOPWORDS and callee not in seen_callees:
                    seen_callees.add(callee)
                    edges.append(make_loop_call_target_edge(rel_path, span.name, line_no, callee))
    return edges


def extract_held_lock_op(line: str) -> str | None:
    """Return lock operation name if line acquires a lock held beyond the statement."""
    match = LOCK_ACQUIRE_RE.search(line)
    if not match:
        return None
    if match.group(3):
        return f"with_{match.group(3).lower()}"
    if match.group(2):
        return match.group(2)
    op = match.group(1)
    if "=" not in line and TEMP_LOCK_CHAIN_RE.search(line):
        return None
    return op


def scan_lock_held_loops_py(
    rel_path: str, span: FunctionSpan
) -> list[dict[str, object]]:
    """Detect Python lock acquisitions held across a subsequent loop in the same scope."""
    active_locks: list[tuple[bool, int, int, str]] = []
    for line_no, line in span.lines[1:]:
        stripped = line.strip()
        if not stripped:
            continue
        indent = len(line) - len(line.lstrip(" \t"))
        while active_locks:
            pop_le, scope_indent, _, _ = active_locks[-1]
            if (pop_le and indent <= scope_indent) or (not pop_le and indent < scope_indent):
                active_locks.pop()
            else:
                break
        if LOCK_RELEASE_RE.search(line) and active_locks:
            active_locks.pop()
            continue
        if active_locks and LOOP_HEADER_RE.search(stripped):
            _, _, lock_line, lock_op = active_locks[-1]
            return [make_lock_held_loop_edge(rel_path, span.name, lock_line, line_no, lock_op)]
        lock_op = extract_held_lock_op(line)
        if lock_op:
            active_locks.append((lock_op.startswith("with_"), indent, line_no, lock_op))
    return []


def scan_lock_held_loops_brace(
    rel_path: str, span: FunctionSpan
) -> list[dict[str, object]]:
    """Detect brace-language lock acquisitions held across a subsequent loop in the same scope."""
    brace_depth = 0
    active_locks: list[tuple[int, int, str]] = []
    for line_no, line in span.lines[1:]:
        stripped = line.strip()
        if not stripped:
            continue
        lead_closes = len(stripped) - len(stripped.lstrip("}"))
        if lead_closes:
            brace_depth = max(0, brace_depth - lead_closes)
            while active_locks and active_locks[-1][0] > brace_depth:
                active_locks.pop()
        if LOCK_RELEASE_RE.search(line) and active_locks:
            active_locks.pop()
        elif active_locks and LOOP_HEADER_RE.search(stripped):
            _, lock_line, lock_op = active_locks[-1]
            return [make_lock_held_loop_edge(rel_path, span.name, lock_line, line_no, lock_op)]
        else:
            lock_op = extract_held_lock_op(line)
            if lock_op:
                active_locks.append((brace_depth, line_no, lock_op))
        rem_closes = line.count("}") - lead_closes
        brace_depth = max(0, brace_depth + line.count("{") - rem_closes)
        while active_locks and active_locks[-1][0] > brace_depth:
            active_locks.pop()
    return []


def scan_lock_held_loops(
    rel_path: str, ext: str, spans: list[FunctionSpan]
) -> list[dict[str, object]]:
    """Detect mutex or rwlock acquisitions held across a loop in the same function scope."""
    edges: list[dict[str, object]] = []
    for span in spans:
        if ext == ".py":
            edges.extend(scan_lock_held_loops_py(rel_path, span))
        elif ext in BRACE_EXTS:
            edges.extend(scan_lock_held_loops_brace(rel_path, span))
    return edges


def make_quad_edge(
    rel_path: str, fn_name: str, line_no: int, callee: str, weight: int
) -> dict[str, object]:
    """Build an idx:quad_loop_call hyperedge."""
    return {
        "edge": "idx:quad_loop_call",
        "nodes": [
            f"file:{rel_path}",
            f"fn:{rel_path}::{fn_name}",
            f"line:{line_no}",
            f"callee:{callee}",
            f"weight:{weight}",
        ],
    }


def make_growth_edge(
    rel_path: str, scope: str, line_no: int, target: str, op: str
) -> dict[str, object]:
    """Build an idx:unbounded_growth hyperedge."""
    return {
        "edge": "idx:unbounded_growth",
        "nodes": [
            f"file:{rel_path}",
            f"scope:{rel_path}::{scope}",
            f"line:{line_no}",
            f"target:{target}",
            f"op:{op}",
        ],
    }


def make_state_edge(
    rel_path: str, fn_name: str, mut_line: int, state_expr: str, check_line: int
) -> dict[str, object]:
    """Build an idx:state_before_validate hyperedge."""
    return {
        "edge": "idx:state_before_validate",
        "nodes": [
            f"file:{rel_path}",
            f"fn:{rel_path}::{fn_name}",
            f"line:{mut_line}",
            f"state:{state_expr}",
            f"check_line:{check_line}",
        ],
    }


def make_fn_has_loop_edge(
    rel_path: str, fn_name: str, loop_line: int
) -> dict[str, object]:
    """Build an idx:fn_has_loop hyperedge."""
    return {
        "edge": "idx:fn_has_loop",
        "nodes": [
            f"file:{rel_path}",
            f"fn:{rel_path}::{fn_name}",
            f"fn_name:{fn_name}",
            f"loop_line:{loop_line}",
        ],
    }


def make_loop_call_target_edge(
    rel_path: str, fn_name: str, call_line: int, callee: str
) -> dict[str, object]:
    """Build an idx:loop_call_target hyperedge."""
    return {
        "edge": "idx:loop_call_target",
        "nodes": [
            f"file:{rel_path}",
            f"fn:{rel_path}::{fn_name}",
            f"line:{call_line}",
            f"fn_name:{callee}",
        ],
    }


def make_lock_held_loop_edge(
    rel_path: str, fn_name: str, lock_line: int, loop_line: int, lock_op: str
) -> dict[str, object]:
    """Build an idx:lock_held_loop hyperedge."""
    return {
        "edge": "idx:lock_held_loop",
        "nodes": [
            f"file:{rel_path}",
            f"fn:{rel_path}::{fn_name}",
            f"lock_line:{lock_line}",
            f"loop_line:{loop_line}",
            f"lock_op:{lock_op}",
        ],
    }


def deduplicate_edges(edges: Iterable[dict[str, object]]) -> list[dict[str, object]]:
    """Preserve deterministic order while removing duplicate hyperedges."""
    seen: set[tuple[str, tuple[str, ...]]] = set()
    unique: list[dict[str, object]] = []
    for item in edges:
        key = (str(item["edge"]), tuple(str(n) for n in item["nodes"]))  # type: ignore[index]
        if key not in seen:
            seen.add(key)
            unique.append(item)
    return unique


def scan_source_file(rel_path: str, content: str) -> list[dict[str, object]]:
    """Run all 5 detectors on a polyglot source file and deduplicate edges."""
    ext = pathlib.PurePosixPath(rel_path.replace("\\", "/")).suffix.lower()
    if ext not in BRACE_EXTS and ext not in (".py", ".sh"):
        return []
    lines = clean_lines(content, ext)
    spans = extract_functions(ext, lines)
    edges: list[dict[str, object]] = []
    edges.extend(scan_quad_loops(rel_path, ext, lines))
    edges.extend(scan_unbounded_growth(rel_path, lines))
    edges.extend(scan_state_before_validate(rel_path, ext, lines))
    edges.extend(scan_nested_loop_calls(rel_path, ext, spans))
    edges.extend(scan_lock_held_loops(rel_path, ext, spans))
    return deduplicate_edges(edges)


def resolve_paths(argv: list[str]) -> tuple[str, str]:
    """Read (rel_path, abs_path) from CLI arguments or stdin JSON payload."""
    if len(argv) >= 3:
        return argv[1], argv[2]
    raw = sys.stdin.read().strip()
    if not raw:
        return "", ""
    payload = json.loads(raw)
    return str(payload.get("rel_path", "")), str(payload.get("abs_path", ""))


def main(argv: list[str]) -> int:
    """Entry point for the PRPL quadratic-loop, leak, and consistency adapter."""
    rel_path, abs_path = resolve_paths(argv)
    if not rel_path or not abs_path:
        return 0
    try:
        content = pathlib.Path(abs_path).read_text(encoding="utf-8", errors="replace")
    except OSError:
        return 0
    for edge in scan_source_file(rel_path, content):
        sys.stdout.write(json.dumps(edge, separators=(",", ":")) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
