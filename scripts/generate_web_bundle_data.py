#!/usr/bin/env python3
"""Bundle real PRPL examples, multi-file projects, and E2E documentation for the Browser IDE."""

from __future__ import annotations

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROTO = ROOT / "prototype" / "PRPL-Draft-6-E2E-v7" / "PRPL"
WEB = ROOT / "web"


def read_opt(p: Path) -> str:
    return p.read_text(encoding="utf-8") if p.is_file() else ""


def main() -> None:
    ex_dir = PROTO / "examples"
    book_dir = PROTO / "book"

    projects = [
        {
            "id": "examples",
            "name": "PRPL Examples (L1–L3)",
            "default_file": "01_adults.prpl",
            "default_level": 2,
            "files": {
                "01_adults.prpl": read_opt(ex_dir / "01_adults.prpl"),
                **{
                    f"data/{p.name}": read_opt(p)
                    for p in sorted((ex_dir / "data").glob("*"))
                    if p.is_file()
                },
                "02_errors.prpl": read_opt(ex_dir / "02_errors.prpl"),
                "03_parallel.prpl": read_opt(ex_dir / "03_parallel.prpl"),
                "04_streams.prpl": read_opt(ex_dir / "04_streams.prpl"),
                "05_science.prpl": read_opt(ex_dir / "05_science.prpl"),
                "06_proofs.prpl": read_opt(ex_dir / "06_proofs.prpl"),
                "07_mistakes.prpl": read_opt(ex_dir / "07_mistakes.prpl"),
                "08_ergonomics_types.prpl": (
                    "// Try backtick multiline templates, nested destructuring, slicing & Day-1 type methods!\n"
                    "let arr = [10, 20, 30, 40, 50]\n"
                    "print(\"last:\", arr[-1], \"slice 1...2:\", arr[1...2], \"last 2:\", arr[-2:])\n"
                    "print(\"doubled >= 60:\", arr.map((x) => x * 2).filter((x) => x >= 60))\n"
                    "\n"
                    "let some_obj = {\n"
                    "    key: \"val\",\n"
                    "    another_key: { some_sub_key: 42 },\n"
                    "    some_key: [1, 2, 3, 4, 5],\n"
                    "}\n"
                    "let { another_key: { some_sub_key: renamed }, some_key: [_, ...tail] } = some_obj\n"
                    "let [head, ...mid, last] = arr\n"
                    "\n"
                    "let summary = `Nested renamed: \"{renamed}\"\n"
                    "Tail after wildcard: {tail}\n"
                    "Head={head}, Mid={mid}, Last={last}`\n"
                    "print(summary)\n"
                ),
            },
        },
        {
            "id": "wasm_jit",
            "name": "Browser WASM-JIT Demo",
            "default_file": "fib_jit.prpl",
            "default_level": 1,
            "files": {
                "fib_jit.prpl": (
                    "// Compiles via Rust prpl-pir -> prpl-backend-wasm-lite -> live WebAssembly.compile!\n"
                    "fn fib(n: int): int {\n"
                    "    if n <= 1 {\n"
                    "        return n\n"
                    "    }\n"
                    "    return fib(n - 1) + fib(n - 2)\n"
                    "}\n"
                    "\n"
                    "fn sum_squares(limit: int): int {\n"
                    "    let mut acc = 0\n"
                    "    let mut i = 1\n"
                    "    for i <= limit {\n"
                    "        acc += i * i\n"
                    "        i += 1\n"
                    "    }\n"
                    "    return acc\n"
                    "}\n"
                    "\n"
                    "print(\"fib(20) = \", fib(20))\n"
                    "print(\"sum_squares(100) = \", sum_squares(100))\n"
                ),
            },
        },
        {
            "id": "shop",
            "name": "Shop Package (Multi-File + Tests)",
            "default_file": "main.prpl",
            "default_level": 2,
            "files": {
                "pkg.toml": read_opt(book_dir / "pkg.toml"),
                "main.prpl": read_opt(book_dir / "main.prpl"),
                "shop.prpl": read_opt(book_dir / "shop.prpl"),
                "07_shop_test.prpl": read_opt(book_dir / "07_shop_test.prpl"),
                "shop_test.prpl": (
                    "// Run with Test, Coverage, or Mutate!\n"
                    "fn double(n: int): int {\n"
                    "    return n * 2\n"
                    "}\n"
                    "\n"
                    "fn grade(score: int): text {\n"
                    "    if score >= 50 {\n"
                    "        return \"pass\"\n"
                    "    }\n"
                    "    return \"fail\"\n"
                    "}\n"
                    "\n"
                    "test \"double is always even\" {\n"
                    "    let n: int(-1_000, 1_000) = any()\n"
                    "    assert(double(n) % 2 == 0, \"result stays even\")\n"
                    "}\n"
                    "\n"
                    "test \"grade {c.score} is {c.want}\" for c in [\n"
                    "    { score: 50, want: \"pass\" },\n"
                    "    { score: 49, want: \"fail\" },\n"
                    "    { score: 95, want: \"pass\" },\n"
                    "] {\n"
                    "    assert(grade(c.score) == c.want)\n"
                    "}\n"
                ),
            },
        },
    ]

    # Combine Language Book, Syntax, Internals, llms.txt, and kb.json
    internals_parts = []
    internals_dir = ROOT / "docs" / "internals"
    if internals_dir.is_dir():
        for p in sorted(internals_dir.glob("*.md")):
            internals_parts.append(p.read_text(encoding="utf-8"))
    internals_md = "\n\n---\n\n".join(internals_parts) or "# PRPL Compiler Internals\n"

    book_md = read_opt(ROOT / "docs" / "language" / "book.md") or read_opt(book_dir / "docs" / "book.md")
    syntax_md = read_opt(PROTO / "PRPL-Syntax.md") or read_opt(ROOT / "PRPL-Syntax.md")
    llms_txt = read_opt(PROTO / "llms.txt") or read_opt(ROOT / "llms.txt")
    kb_json = read_opt(book_dir / "docs" / "kb.json") or read_opt(ROOT / "docs" / "kb.json") or "{}"

    WEB.mkdir(parents=True, exist_ok=True)
    (WEB / "projects.json").write_text(
        json.dumps(projects, indent=2) + "\n", encoding="utf-8"
    )
    (WEB / "docs_data.json").write_text(
        json.dumps(
            {
                "book": book_md,
                "syntax": syntax_md,
                "internals": internals_md,
                "llms": llms_txt,
                "kb_json": kb_json,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    print(f"Generated {WEB / 'projects.json'} ({len(projects)} projects) and {WEB / 'docs_data.json'}")


if __name__ == "__main__":
    main()
