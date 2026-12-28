#!/usr/bin/env python3
"""Deterministic ASD-STE100 + ISO 24495-1 prose checker.

Checks:
  1. Every prose sentence has at most 20 words (S-DOC-3, S-KB-2).
  2. No prose paragraph exceeds 6 sentences (ISO 24495-1 readability).
  3. Runs Vale (when installed) with `.vale.ini` (PRPL-STE + ISO-24495-1).
"""

from __future__ import annotations

import re
import shutil
import subprocess
import sys
from pathlib import Path

MAX_WORDS = 20
MAX_SENTENCES_PER_PARAGRAPH = 6
ROOT = Path(__file__).resolve().parent.parent


def strip_markdown_code(text: str) -> list[tuple[int, str]]:
    """Keep structural Markdown blocks separate, including table cells and headings."""
    out: list[tuple[int, str]] = []
    fence = ""
    for idx, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        marker = re.match(r"^(`{3,}|~{3,})", line)
        if marker:
            if not fence:
                fence = marker[1]
            elif line.startswith(fence):
                fence = ""
            out.append((idx, ""))
            continue
        if (
            fence
            or line.startswith(("<!--", "---", "===", "$$", "**Keywords:**"))
            or re.match(r"^(?:[-*+]\s+|\d+[.)]\s+)?\[\d+\]\s+", line)
            or "DOI:" in line
            or re.match(r"^\d+\.\s+[A-Z]\.\s", line)
        ):
            out.append((idx, ""))
            continue
        cleaned = re.sub(r"`[^`]+`", "CODE", line)
        cleaned = re.sub(r"\$[^$]+\$", "MATH", cleaned)
        cleaned = re.sub(r"!?\[([^\]]+)\]\([^)]+\)", r"\1", cleaned)
        cleaned = cleaned.replace("**", "").replace("__", "")
        if line.startswith("|"):
            for cell in re.split(r"(?<!\\)\|", cleaned.strip("|")):
                out.extend([(idx, ""), (idx, cell.strip())])
            out.append((idx, ""))
        else:
            marker = re.match(r"^(?:#{1,6}|>|[-*+]|\d+[.)])\s+", cleaned)
            if marker:
                out.append((idx, ""))
                cleaned = cleaned[marker.end():]
            out.append((idx, cleaned))
            if line.startswith("#"):
                out.append((idx, ""))
    return out


def split_sentences(paragraph: str) -> list[str]:
    """Split a prose paragraph into sentences."""
    # Protect common abbreviations / decimals like 0.1.0 or e.g.
    text = re.sub(r"(?<=\d)\.(?=\d)", "_", paragraph)
    parts = re.split(r"(?<=[.!?])\s+", text.strip())
    return [p.strip() for p in parts if p.strip()]


def count_words(sentence: str) -> int:
    tokens = re.findall(r"[A-Za-z0-9_'-]+", sentence)
    return len(tokens)


def check_file(path: Path) -> list[str]:
    return check_text(str(path), path.read_text(encoding="utf-8"))


def check_text(path: str, text: str) -> list[str]:
    errors: list[str] = []
    lines = strip_markdown_code(text)
    para_lines: list[tuple[int, str]] = []

    def flush_para() -> None:
        if not para_lines:
            return
        start_line = para_lines[0][0]
        joined = " ".join(txt for _, txt in para_lines)
        sentences = split_sentences(joined)
        if len(sentences) > MAX_SENTENCES_PER_PARAGRAPH:
            errors.append(
                f"{path}:{start_line}: paragraph has {len(sentences)} sentences "
                f"(max {MAX_SENTENCES_PER_PARAGRAPH}, ISO 24495-1)"
            )
        for sent in sentences:
            words = count_words(sent)
            if words > MAX_WORDS:
                errors.append(
                    f"{path}:{start_line}: sentence has {words} words (max {MAX_WORDS}, S-DOC-3): "
                    f'"{sent[:80]}"'
                )
        para_lines.clear()

    for line_no, text in lines:
        if not text:
            flush_para()
        else:
            # List items are checked individually as independent statements
            para_lines.append((line_no, text))
            if text.endswith((".", "!", "?", ":")):
                flush_para()
    flush_para()
    return errors


def main(argv: list[str]) -> int:
    paths = [Path(a) for a in argv if not a.startswith("--")]
    skip_vale = "--no-vale" in argv
    if not paths:
        print("Usage: check_prose.py [--no-vale] <file.md> ...", file=sys.stderr)
        return 2

    all_errors: list[str] = []
    for p in paths:
        if p.is_file():
            all_errors.extend(check_file(p))

    if not skip_vale:
        vale = shutil.which("vale")
        if vale is None:
            all_errors.append("vale is not installed on PATH (required for ASD-STE100 / ISO 24495-1 gate)")
        else:
            res = subprocess.run(
                [vale, "--config", str(ROOT / ".vale.ini"), *[str(p) for p in paths]],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            if res.returncode != 0:
                if res.stdout.strip():
                    all_errors.append(res.stdout.strip())
                if res.stderr.strip():
                    all_errors.append(res.stderr.strip())

    if all_errors:
        for e in all_errors:
            print(e, file=sys.stderr)
        return 1
    print(f"Prose check passed ({len(paths)} file(s)).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
