"""Rebuild the published books from executable lessons and compare all owned pages."""

import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import tomllib

from staged_files import staged_files

ROOT = Path(__file__).resolve().parents[1]
SOURCE = Path("docs/books_doc_test.prpl")
CURRICULUM = SOURCE.with_suffix(".lessons.toml")
BOOKS = (Path("docs/language"), Path("docs/internals"))
REFERENCES = (Path("docs/kb.json"), Path("man/prpl.1"), Path("docs/PRPL-Syntax.md"))
INDEX_PATHS = (SOURCE, CURRICULUM, *BOOKS, "docs/data", *REFERENCES)


def pages(root, directories):
    return {page.relative_to(root) for directory in directories
            for page in (root / directory).rglob("*.md")}


def required_outputs(checkout):
    curriculum = checkout / CURRICULUM
    if not curriculum.is_file():
        raise ValueError(f"Missing required lesson curriculum: {CURRICULUM}")
    manifest = tomllib.loads(curriculum.read_text())
    lessons = manifest["lessons"]
    pages = {Path("docs", slug + ".md") for slug in lessons if not slug.startswith("syntax/")}
    if any(slug.startswith("syntax/") for slug in lessons) and not manifest.get("syntax_reference"):
        raise ValueError("Inline programs require the syntax reference")
    for book in BOOKS:
        if not any(path.parent == book for path in pages):
            raise ValueError(f"Missing required lessons for {book}")
    return pages | {book / "index.md" for book in BOOKS} | {BOOKS[0] / "book.md", *REFERENCES}


def verify(cli, checkout):
    required = required_outputs(checkout)
    with TemporaryDirectory(prefix="prpl-book-") as work:
        generated = Path(work)
        subprocess.run([cli, "doc", checkout / SOURCE], cwd=generated, check=True)
        files = {path.relative_to(generated) for path in generated.rglob("*") if path.is_file()}
        if required != files:
            raise ValueError(f"Book output inventory differs: {sorted(required ^ files)}")
        for path in sorted(required | pages(checkout, BOOKS)):
            if path not in files:
                raise ValueError(f"No passing lesson generated {path}")
            published = checkout / path
            if not published.is_file() or published.read_bytes() != (generated / path).read_bytes():
                raise ValueError(f"Generated documentation differs: {path}")


def verify_index(cli, checkout=ROOT):
    with staged_files(checkout, INDEX_PATHS) as staged:
        verify(cli, staged)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--staged", action="store_true")
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    if args.staged:
        verify_index(cli)
    else:
        verify(cli, ROOT)


if __name__ == "__main__":
    main()
