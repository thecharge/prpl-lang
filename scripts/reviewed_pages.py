"""Require a review outcome for each exact page in the public bundle."""

import csv
from hashlib import sha256
from pathlib import Path

from published_prose import published_html

INVENTORY = Path("tooling/standards/reviewed_pages.csv")


def review_errors(site, inventory):
    pages = {path.relative_to(site).as_posix(): path for path in published_html(site)}
    seen = set()
    with inventory.open(newline="") as stream:
        for row in csv.DictReader(stream):
            name = row["page"]
            if name in seen or name not in pages:
                yield f"Unexpected or duplicate page review: {name}"
                continue
            seen.add(name)
            if row["status"] not in ("checked", "fixed") or not row["instruction"].strip():
                yield f"Unresolved instruction: {name}"
            if row["sha256"] != sha256(pages[name].read_bytes()).hexdigest():
                yield f"Review the changed instructions on {name}"
    for name in sorted(pages.keys() - seen):
        yield f"Unreviewed page: {name}"
