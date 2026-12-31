---
name: prpl-docs-and-release-hygiene
description: Enforce plain-English prose, template-first docs, site synchronization, and native formatting hygiene.
---

## Trigger

Load before editing `docs/**`, `README.md`, `AGENTS.md`, `web/**`, `site/**`, templates, inventories, or C/C++ files.

## Docs And Hygiene Rules

1. Keep every prose sentence at most 20 words in active voice (`scripts/check_prose.py`).
2. Keep all entries in `prpl-terms.txt` lowercase, sorted, and unique.
3. Never hand-edit generated files such as `README.md`, `docs/PRPL-Syntax.md`, or `web/docs_data.json`.
4. Edit backing templates or doc tests and regenerate published outputs.
5. Preserve exact Rust `format!` brace escaping when editing `.md.in` templates.
6. Update `tests/language/test_inventory.csv` whenever language tests change.
7. Regenerate web bundle data and check site drift and links before handoff.
8. Format all C and C++ edits with `clang-format`.

## Verification Commands

```sh
target/debug/prpl doc --readme --check docs/readme_doc_test.prpl
target/debug/prpl doc --check docs/books_doc_test.prpl
python3 -B scripts/generate_web_bundle_data.py
python3 -B scripts/build_pages.py --check-drift --check-links
python3 -B scripts/check_prose.py <modified_md_files>
tooling/standards/run.sh tooling/standards/native_format.py --staged
```
