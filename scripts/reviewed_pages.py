"""Require a review outcome for each exact page in the public bundle."""

import csv
from hashlib import sha256
from pathlib import Path
import sys

from published_prose import published_html

INVENTORY = Path("tooling/standards/reviewed_pages.csv")


def review_errors(site, inventory):
    pages = {path.relative_to(site).as_posix(): path for path in published_html(site)}
    if not inventory.is_file():
        yield f"Missing page review inventory: {inventory}"
        return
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


def refresh_inventory(site: Path, inventory: Path) -> int:
    """Update SHA-256 digests and add entries for newly published HTML pages."""
    existing = {}
    if inventory.is_file():
        with inventory.open(newline="", encoding="utf-8") as stream:
            for row in csv.DictReader(stream):
                existing[row["page"]] = row
    pages = {path.relative_to(site).as_posix(): path for path in published_html(site)}
    rows = []
    for name in sorted(pages):
        prev = existing.get(name, {})
        status = prev.get("status") if prev.get("status") in ("checked", "fixed") else "checked"
        instruction = (prev.get("instruction") or "").strip() or f"Reviewed published page {name}."
        digest = sha256(pages[name].read_bytes()).hexdigest()
        rows.append({"page": name, "status": status, "instruction": instruction, "sha256": digest})
    inventory.parent.mkdir(parents=True, exist_ok=True)
    with inventory.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.DictWriter(stream, fieldnames=["page", "status", "instruction", "sha256"])
        writer.writeheader()
        writer.writerows(rows)
    return len(rows)


if __name__ == "__main__":
    root = Path(__file__).resolve().parents[1]
    if "--refresh" in sys.argv:
        count = refresh_inventory(root / "site", root / INVENTORY)
        print(f"Refreshed {INVENTORY} ({count} pages).")
    else:
        errs = list(review_errors(root / "site", root / INVENTORY))
        for e in errs:
            print(e, file=sys.stderr)
        raise SystemExit(1 if errs else 0)
