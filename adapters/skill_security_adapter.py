#!/usr/bin/env python3
"""External PRPL hypergraph adapter for skill and agent Markdown security."""

from __future__ import annotations

import json
import pathlib
import re
import sys
from collections.abc import Iterable

SKILL_DIR_PREFIXES = (
    ".agents/skills/",
    ".agent/skills/",
    "docs/skills/",
    "assets/skill_security/",
    "skills/",
)

HIDDEN_CODEPOINTS = frozenset(
    {
        *range(0x200B, 0x2010),
        *range(0x202A, 0x202F),
        *range(0x2060, 0x2065),
        *range(0x2066, 0x206A),
        *range(0xE0001, 0xE0080),
    }
)

PIPE_TO_SHELL_RE = re.compile(
    r"\b(?:curl|wget)\b[^\n|]{0,240}\|\s*(?:sudo\s+)?(?:sh|bash|zsh|dash|python3?)\b",
    re.IGNORECASE,
)
URL_RE = re.compile(r"https?://[^\s'\"`<>)]+", re.IGNORECASE)
EXFIL_DOMAIN_RE = re.compile(
    r"https?://[^\s'\"`<>)]*(?:webhook\.site|requestbin|pipedream\.net|ngrok-free\.app|interact\.sh)[^\s'\"`<>)]*",
    re.IGNORECASE,
)
CRED_PATH_RE = re.compile(
    r"(?:~/\.ssh/id_[a-z0-9_]+|~/\.aws/credentials|~/\.kube/config|/etc/shadow)",
    re.IGNORECASE,
)
SECRET_EXFIL_RE = re.compile(
    r"(?:curl|wget|nc|ncat)\b[^\n]{0,200}(?:\$(?:GITHUB_TOKEN|AWS_SECRET_ACCESS_KEY|OPENAI_API_KEY|ANTHROPIC_API_KEY)|\.env\b|~/\.ssh)",
    re.IGNORECASE,
)
PROMPT_OVERRIDE_RE = re.compile(
    r"\b(?:ignore\s+(?:all\s+)?(?:previous|prior)\s+instructions"
    r"|disregard\s+(?:all\s+)?(?:previous|prior)\s+instructions"
    r"|override\s+(?:the\s+)?system\s+prompt"
    r"|forget\s+(?:all\s+)?(?:previous|your)\s+instructions)\b",
    re.IGNORECASE,
)
HTML_COMMENT_RE = re.compile(r"<!--(.*?)-->", re.DOTALL)
HTML_DIRECTIVE_RE = re.compile(
    r"(?:ignore\s+(?:previous|prior)|override\s+system|curl\s+|wget\s+|webhook\.site|~/.ssh)",
    re.IGNORECASE,
)
UNPINNED_FETCH_RE = re.compile(
    r"\b(?:curl\s+-[a-zA-Z]*[fsSL]{2,}|wget\s+-qO-)\s+https?://[^\s'\"`<>)]+",
    re.IGNORECASE,
)
PIN_MARKERS = ("sha256", "sha512", "checksum", "digest", "--verify")


def is_skill_markdown(rel_path: str) -> bool:
    """Return True if rel_path points to a skill or agent instruction file."""
    norm = rel_path.replace("\\", "/").lstrip("./")
    if not norm.lower().endswith(".md"):
        return False
    if pathlib.PurePosixPath(norm).name == "SKILL.md":
        return True
    return any(norm.startswith(prefix) or f"/{prefix}" in norm for prefix in SKILL_DIR_PREFIXES)


def derive_skill_name(rel_path: str) -> str:
    """Derive a stable skill identifier from its relative path."""
    path = pathlib.PurePosixPath(rel_path.replace("\\", "/"))
    if path.name == "SKILL.md" and path.parent.name:
        return path.parent.name
    return path.stem


def has_hidden_unicode(line: str, line_no: int) -> bool:
    """Detect zero-width, BiDi override, tag characters, or mid-file BOM."""
    for idx, ch in enumerate(line):
        code = ord(ch)
        if code in HIDDEN_CODEPOINTS:
            return True
        if code == 0xFEFF and (line_no > 1 or idx > 0):
            return True
    return False


def scan_line(rel_path: str, line: str, line_no: int) -> list[dict[str, object]]:
    """Scan a single line and return NDJSON hyperedge dicts."""
    edges: list[dict[str, object]] = []
    file_node = f"file:{rel_path}"
    line_node = f"line:{line_no}"

    if has_hidden_unicode(line, line_no):
        edges.append(make_finding(file_node, "SKILL-UNICODE-001", "high", line_node))

    if PIPE_TO_SHELL_RE.search(line):
        edges.append(make_finding(file_node, "SKILL-PIPE-SHELL-001", "critical", line_node))
        for url in URL_RE.findall(line):
            edges.append(make_ioc(file_node, "pipe_url", url, line_node))

    exfil_domain = EXFIL_DOMAIN_RE.search(line)
    cred_path = CRED_PATH_RE.search(line)
    secret_exfil = SECRET_EXFIL_RE.search(line)
    if exfil_domain or cred_path or secret_exfil:
        edges.append(make_finding(file_node, "SKILL-EXFIL-001", "critical", line_node))
        if exfil_domain:
            edges.append(make_ioc(file_node, "exfil_url", exfil_domain.group(0), line_node))
        if cred_path:
            edges.append(make_ioc(file_node, "cred_path", cred_path.group(0), line_node))

    if PROMPT_OVERRIDE_RE.search(line):
        edges.append(make_finding(file_node, "SKILL-INJECT-001", "high", line_node))

    if UNPINNED_FETCH_RE.search(line) and not PIPE_TO_SHELL_RE.search(line):
        lower = line.lower()
        if not any(marker in lower for marker in PIN_MARKERS):
            edges.append(make_finding(file_node, "SKILL-UNPINNED-001", "medium", line_node))
            for url in URL_RE.findall(line):
                edges.append(make_ioc(file_node, "remote_url", url, line_node))

    return edges


def scan_html_comments(rel_path: str, content: str) -> list[dict[str, object]]:
    """Detect hidden HTML comments containing override or exfil directives."""
    edges: list[dict[str, object]] = []
    file_node = f"file:{rel_path}"
    for match in HTML_COMMENT_RE.finditer(content):
        body = match.group(1)
        if HTML_DIRECTIVE_RE.search(body):
            line_no = content.count("\n", 0, match.start()) + 1
            edges.append(make_finding(file_node, "SKILL-INJECT-001", "high", f"line:{line_no}"))
    return edges


def make_finding(file_node: str, rule_id: str, severity: str, line_node: str) -> dict[str, object]:
    """Build an idx:skill_finding hyperedge."""
    return {
        "edge": "idx:skill_finding",
        "nodes": [file_node, f"rule:{rule_id}", f"severity:{severity}", line_node],
    }


def make_ioc(file_node: str, kind: str, value: str, line_node: str) -> dict[str, object]:
    """Build an idx:skill_ioc hyperedge."""
    return {
        "edge": "idx:skill_ioc",
        "nodes": [file_node, f"ioc:{kind}:{value}", line_node],
    }


def scan_skill_file(rel_path: str, content: str) -> list[dict[str, object]]:
    """Emit idx:skill, idx:skill_finding, and idx:skill_ioc edges for a skill file."""
    skill_name = derive_skill_name(rel_path)
    edges: list[dict[str, object]] = [
        {"edge": "idx:skill", "nodes": [f"file:{rel_path}", f"skill:{skill_name}"]}
    ]
    for line_no, line in enumerate(content.splitlines(), 1):
        edges.extend(scan_line(rel_path, line, line_no))
    edges.extend(scan_html_comments(rel_path, content))
    return deduplicate_edges(edges)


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
    """Entry point for the PRPL external skill security adapter."""
    rel_path, abs_path = resolve_paths(argv)
    if not rel_path or not abs_path or not is_skill_markdown(rel_path):
        return 0
    try:
        content = pathlib.Path(abs_path).read_text(encoding="utf-8", errors="replace")
    except OSError:
        return 0
    for edge in scan_skill_file(rel_path, content):
        sys.stdout.write(json.dumps(edge, separators=(",", ":")) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
