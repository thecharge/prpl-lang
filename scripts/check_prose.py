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
    """Return (1-based line, prose line) skipping fenced blocks, tables, headings, and HTML."""
    out: list[tuple[int, str]] = []
    in_fence = False
    for idx, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if line.startswith("```"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        if not line:
            out.append((idx, ""))
            continue
        if line.startswith(("#", "|", ">", "<!--", "---", "===")):
            out.append((idx, ""))
            continue
        # Strip leading list markers like "- ", "* ", "1. "
        cleaned = re.sub(r"^(?:[-*+]|\d+\.)\s+", "", line)
        # Remove inline markdown links [text](url) -> text
        cleaned = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", cleaned)
        # Remove inline code spans for word counting of prose, counting each code token as 1 word
        cleaned = re.sub(r"`[^`]+`", "CODE", cleaned)
        # Remove bold/italic markers
        cleaned = cleaned.replace("**", "").replace("__", "")
        out.append((idx, cleaned))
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
    errors: list[str] = []
    lines = strip_markdown_code(path.read_text(encoding="utf-8"))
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
