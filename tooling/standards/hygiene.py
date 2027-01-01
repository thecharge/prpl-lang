"""Enforce 100% repo-wide Rust, C, Python, JS/TS, and PRPL hygiene rules."""

import argparse
import re
import subprocess
import tomllib
from dataclasses import dataclass
from pathlib import Path

from check import POLICY, git_paths, read_source
from complexity import file_length, prpl_metrics
from vendor import verified_git_files


@dataclass(frozen=True, order=True)
class HygieneFinding:
    path: str
    line: int
    rule: str


RUST_TODO_RE = re.compile(r"\b(todo|unimplemented)!\s*\(")
RUST_UNSAFE_RE = re.compile(r"\bunsafe\s*(?:\{|fn\b|impl\b|trait\b)")
RUST_UNWRAP_RE = re.compile(r"\.unwrap\s*\(")
RUST_RAW_TEMP_DIR_RE = re.compile(r"\bstd::env::temp_dir\s*\(\s*\)\s*\.join\s*\(")
SQLITE_CAST_LIKE_RE = re.compile(r"\bCAST\s*\([^)]+\bAS\s+TEXT\s*\)\s+LIKE\b", re.IGNORECASE)
SQLITE_UNMATERIALIZED_RECURSIVE_RE = re.compile(
    r"\bWITH\s+RECURSIVE\s+[A-Za-z_]\w*(?:\s*\([^)]*\))?\s+AS\s+(?!MATERIALIZED\b)\(",
    re.IGNORECASE,
)
BANNED_C_API_RE = re.compile(r"\b(strcpy|strcat|sprintf|gets|vsprintf)\s*\(")
BANNED_C_EXEC_RE = re.compile(r"\b(execlp|system|popen)\s*\(")
BANNED_JS_SINK_RE = re.compile(r"(?<![.\w])(eval|document\.write)\s*\(|\bnew\s+Function\s*\(")
TS_ANY_RE = re.compile(r"\bas\s+any\b|:\s*any\b")
BANNED_PY_SINK_RE = re.compile(r"(?<![.\w])(eval|exec)\s*\(|\bos\.system\s*\(")

# Minimal shrinking allowlists for pre-8.9 sites with dedicated removal tasks.
# Each entry caps the exact allowed occurrence count; any new occurrence fails closed.
SQLITE_CAST_LIKE_ALLOWLIST: dict[str, int] = {
    "crates/prpl-query/tests/hypervec_e2e.rs": 1,  # Task 4.1
    "crates/prpl-query/tests/loop_leak_gate.rs": 3,  # Task 4.1
}
SQLITE_UNMATERIALIZED_RECURSIVE_ALLOWLIST: dict[str, int] = {}
C_EXEC_ALLOWLIST: dict[str, int] = {}

JS_EXTENSIONS = {".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx"}
TS_EXTENSIONS = {".ts", ".tsx"}
C_EXTENSIONS = {".c", ".h"}
SKIP_PREFIXES = ("site/", "web/pkg/", "node_modules/")


def _is_test_rust_path(path: str) -> bool:
    return (
        "/tests/" in path
        or path.startswith("tests/")
        or path.endswith("_test.rs")
        or path.endswith("_tests.rs")
        or path.endswith("/tests.rs")
    )


def _rust_prod_lines(source: str) -> list[tuple[int, str]]:
    """Return (1-indexed line, text) for production code before #[cfg(test)]."""
    out = []
    for idx, line in enumerate(source.splitlines(), start=1):
        trimmed = line.lstrip()
        if trimmed.startswith("#[cfg(test)]"):
            break
        if trimmed.startswith("//"):
            continue
        out.append((idx, line))
    return out


def _count_rust_unwraps(source: str) -> int:
    return sum(len(RUST_UNWRAP_RE.findall(line)) for _, line in _rust_prod_lines(source))


def _strip_c_strings_and_comments(line: str) -> str:
    stripped = line.lstrip()
    if stripped.startswith(("//", "/*", "*")):
        return ""
    return stripped


def scan_rust_file(path: str, source: str, previous: str | None = None) -> list[HygieneFinding]:
    if not (path.startswith("crates/") and "/src/" in path and path.endswith(".rs")):
        return []
    if _is_test_rust_path(path):
        return []
    findings = []
    for idx, line in _rust_prod_lines(source):
        if RUST_TODO_RE.search(line):
            findings.append(HygieneFinding(path, idx, "rust-todo-or-unimplemented"))
        if RUST_UNSAFE_RE.search(line):
            findings.append(HygieneFinding(path, idx, "rust-unsafe-block"))
    if previous is not None:
        cur_unwraps = _count_rust_unwraps(source)
        prev_unwraps = _count_rust_unwraps(previous)
        if cur_unwraps > prev_unwraps:
            findings.append(
                HygieneFinding(
                    path,
                    1,
                    f"rust-unwrap-regression ({cur_unwraps} > {prev_unwraps} in HEAD)",
                )
            )
    return findings


def _rust_non_comment_source(source: str) -> str:
    """Return source with full-line // comments blanked to preserve line numbers."""
    lines = []
    for line in source.splitlines():
        lines.append("" if line.lstrip().startswith("//") else line)
    return "\n".join(lines)


def scan_rust_temp_dir(path: str, source: str) -> list[HygieneFinding]:
    if not (path.startswith("crates/") and path.endswith(".rs")):
        return []
    findings = []
    for idx, line in enumerate(source.splitlines(), start=1):
        trimmed = line.lstrip()
        if trimmed.startswith("//"):
            continue
        code = line.split("//", 1)[0]
        if RUST_RAW_TEMP_DIR_RE.search(code):
            findings.append(
                HygieneFinding(
                    path,
                    idx,
                    "rust-raw-temp-dir (use tempfile::tempdir() or prpl_test_support)",
                )
            )
    return findings


def scan_rust_sql(path: str, source: str) -> list[HygieneFinding]:
    if not (path.startswith("crates/") and path.endswith(".rs")):
        return []
    findings = []
    clean_source = _rust_non_comment_source(source)

    cast_matches = list(SQLITE_CAST_LIKE_RE.finditer(clean_source))
    cast_allowed = SQLITE_CAST_LIKE_ALLOWLIST.get(path, 0)
    if len(cast_matches) > cast_allowed:
        for match in cast_matches[cast_allowed:]:
            line_no = 1 + clean_source[: match.start()].count("\n")
            findings.append(
                HygieneFinding(
                    path,
                    line_no,
                    "sqlite-cast-like-scan (use QueryFactory::prefix_bounds)",
                )
            )

    rec_matches = list(SQLITE_UNMATERIALIZED_RECURSIVE_RE.finditer(clean_source))
    rec_allowed = SQLITE_UNMATERIALIZED_RECURSIVE_ALLOWLIST.get(path, 0)
    if len(rec_matches) > rec_allowed:
        for match in rec_matches[rec_allowed:]:
            line_no = 1 + clean_source[: match.start()].count("\n")
            findings.append(
                HygieneFinding(
                    path,
                    line_no,
                    "sqlite-unmaterialized-recursive-cte (add AS MATERIALIZED)",
                )
            )
    return findings


def scan_c_file(path: str, source: str) -> list[HygieneFinding]:
    if Path(path).suffix.lower() not in C_EXTENSIONS:
        return []
    if path.startswith("lang-bench-360/"):
        return []
    findings = []
    exec_matches: list[tuple[int, str]] = []
    check_c_exec = path.startswith("crates/prpl-backend-c11/c_src/")
    for idx, line in enumerate(source.splitlines(), start=1):
        code = _strip_c_strings_and_comments(line)
        if not code:
            continue
        match = BANNED_C_API_RE.search(code)
        if match:
            findings.append(
                HygieneFinding(
                    path,
                    idx,
                    f"c-banned-unsafe-api ({match.group(1)}: use snprintf/memcpy)",
                )
            )
        if check_c_exec:
            for exec_match in BANNED_C_EXEC_RE.finditer(code):
                exec_matches.append((idx, exec_match.group(1)))
    exec_allowed = C_EXEC_ALLOWLIST.get(path, 0)
    if len(exec_matches) > exec_allowed:
        for idx, api in exec_matches[exec_allowed:]:
            findings.append(
                HygieneFinding(
                    path,
                    idx,
                    f"c-path-hijack-exec ({api}: avoid PATH-hijack/shell execution)",
                )
            )
    return findings


def scan_python_file(path: str, source: str) -> list[HygieneFinding]:
    if not path.endswith(".py") or path.startswith("lang-bench-360/"):
        return []
    if path in {"tooling/standards/hygiene.py", "tooling/standards/test_hygiene.py"}:
        return []
    findings = []
    for idx, line in enumerate(source.splitlines(), start=1):
        trimmed = line.lstrip()
        if trimmed.startswith("#"):
            continue
        if BANNED_PY_SINK_RE.search(line):
            findings.append(HygieneFinding(path, idx, "python-banned-dynamic-exec"))
    return findings


def scan_js_ts_file(path: str, source: str) -> list[HygieneFinding]:
    suffix = Path(path).suffix.lower()
    if suffix not in JS_EXTENSIONS or path.startswith("lang-bench-360/"):
        return []
    findings = []
    for idx, line in enumerate(source.splitlines(), start=1):
        trimmed = line.lstrip()
        if trimmed.startswith(("//", "/*", "*")):
            continue
        if BANNED_JS_SINK_RE.search(line):
            findings.append(HygieneFinding(path, idx, "js-banned-unsafe-sink"))
        if suffix in TS_EXTENSIONS and TS_ANY_RE.search(line):
            findings.append(HygieneFinding(path, idx, "ts-explicit-any"))
    return findings


def scan_lang_bench_prpl(path: str, source: str, max_cc: int, max_lines: int) -> list[HygieneFinding]:
    if not (path.startswith("lang-bench-360/") and path.endswith(".prpl")):
        return []
    findings = []
    if file_length(path, source, max_lines):
        findings.append(HygieneFinding(path, 1, f"prpl-file-length (maximum {max_lines})"))
    for name, line, cc, _length, _nest in prpl_metrics(source):
        if cc > max_cc:
            findings.append(
                HygieneFinding(path, line, f"prpl-complexity ({name}: {cc} > {max_cc})")
            )
    return findings


def check_workspace_lints(staged: bool) -> list[HygieneFinding]:
    findings = []
    root_toml = read_source("Cargo.toml", staged) if Path("Cargo.toml").is_file() else ""
    if root_toml and 'unsafe_code = "forbid"' not in root_toml:
        findings.append(HygieneFinding("Cargo.toml", 1, 'rust-workspace-missing-forbid-unsafe'))
    for manifest in sorted(Path("crates").glob("*/Cargo.toml")):
        rel = manifest.as_posix()
        text = read_source(rel, staged) if staged else manifest.read_text(encoding="utf-8")
        if "[lints]" not in text or "workspace = true" not in text:
            findings.append(HygieneFinding(rel, 1, "rust-crate-missing-workspace-lints"))
    return findings


def _head_source(path: str) -> str:
    proc = subprocess.run(["git", "show", f"HEAD:{path}"], capture_output=True)
    return proc.stdout.decode(errors="ignore") if proc.returncode == 0 else ""


def scan_file(
    path: str,
    source: str,
    max_cc: int,
    max_lines: int,
    previous: str | None = None,
) -> list[HygieneFinding]:
    if path.startswith(SKIP_PREFIXES):
        return []
    findings = []
    findings.extend(scan_rust_file(path, source, previous))
    findings.extend(scan_rust_temp_dir(path, source))
    findings.extend(scan_rust_sql(path, source))
    findings.extend(scan_c_file(path, source))
    findings.extend(scan_python_file(path, source))
    findings.extend(scan_js_ts_file(path, source))
    findings.extend(scan_lang_bench_prpl(path, source, max_cc, max_lines))
    return sorted(set(findings))


def _dirty_rust_files() -> set[str]:
    proc = subprocess.run(
        ["git", "status", "--porcelain", "-z"], capture_output=True, check=True
    )
    dirty = set()
    for entry in proc.stdout.decode(errors="ignore").split("\0"):
        if len(entry) > 3:
            path = entry[3:].split(" -> ")[-1]
            if path.endswith(".rs"):
                dirty.add(path)
    return dirty


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staged", action="store_true")
    args = parser.parse_args()
    policy = tomllib.loads(read_source(POLICY, args.staged))["complexity"]
    paths = (
        git_paths("diff", "--cached", "--name-only", "--diff-filter=ACMR")
        if args.staged
        else git_paths("ls-files", "--cached", "--others", "--exclude-standard")
    )
    try:
        vendor = verified_git_files(policy["vendor"], args.staged, require_all=False)
    except (OSError, ValueError) as error:
        print(error)
        return 1

    dirty_rs = set() if args.staged else _dirty_rust_files()
    findings = check_workspace_lints(args.staged)
    for path in paths:
        if path in vendor or path.startswith(SKIP_PREFIXES):
            continue
        if not args.staged and not Path(path).is_file():
            continue
        suffix = Path(path).suffix.lower()
        if suffix not in (C_EXTENSIONS | JS_EXTENSIONS | {".rs", ".py", ".prpl"}):
            continue
        source = read_source(path, args.staged)
        previous = _head_source(path) if (args.staged or path in dirty_rs) else None
        findings.extend(
            scan_file(path, source, policy["maximum"], policy["max_file_lines"], previous)
        )

    for issue in sorted(set(findings)):
        print(f"{issue.path}:{issue.line}: {issue.rule}")
    print(f"Hygiene violations: {len(set(findings))}")
    return int(bool(findings))


if __name__ == "__main__":
    raise SystemExit(main())
