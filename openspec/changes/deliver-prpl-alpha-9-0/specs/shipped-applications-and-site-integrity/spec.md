## ADDED Requirements

### Requirement: Local-fixture end-to-end verification of shipped examples and services
All shipped examples and services affected in `FINDINGS.csv` (`R07`, `R08`, `R13`, `X06`, `X14`, `X21`, `X24`) SHALL execute against deterministic local fixtures asserting final state, cleanup, and safe failure on missing configuration (`applications.csv`, `logs`): package examples with root-path validation, `examples/yesterday` printing elapsed time and step counts separately under controlled load without weakening budgets, `examples/tasks_api` with explicit secret enforcement, `examples/vector_db` live write + restart + persisted journal recovery, `examples/x_feed_prpl` across both VM memory engines, `examples/household_power` byte-exact parity across both `65,536` and `4,093` byte block sizes against the independent Python reference, and all 95+ discovered package entrypoints passing spelling and inline test discovery.

#### Scenario: Vector DB restart recovery and Household Power dual block sizes pass with final-state assertions
- **WHEN** the shipped application suite runs `examples/vector_db` through write-restart-readback and `examples/household_power` at 65,536 and 4,093 byte blocks
- **THEN** persisted vector records recover intact after restart, both block sizes match all 1,440 minute bins and totals byte-for-byte, and every service cleans up cleanly

### Requirement: Normal-workflow site regeneration and release data consistency
`site/` SHALL be regenerated strictly through its normal build workflow (zero hand-edited charts or substituted data), refreshing all 28 scalar inputs (`X20`, clearing all 190 `DOC-STANDARDS FAIL` lines and `commands_build/llvm.rs` digest drift), restoring the onward benchmark link on `site/design-system.html` (`X07`), rendering all 10 guide figures including `targets-and-os` (`X08`), generating design theme proofs and `emit.prpl` from the same published token digest (`X13`), binding HyperVec Paper Section 7.1 statistics to dated revision receipts (`X30`), passing generated `README.md` + `man/prpl.1` checks (`R15`), passing mobile glyph-width (`X11`) and automated + manual accessibility checks (`X12`), and confirming the regenerated `Speed Across W1–W6` report (`report.html`) matches raw medians, rank order, and candidate compiler digest (`site.json`, `screenshots`, `link-check.log`).

#### Scenario: Regenerated site passes all docs gates, figure checks, link checks, and report-to-raw-data parity
- **WHEN** `scripts/build_pages.py --check-drift --check-links`, `scripts/check_docs_standards.py`, `web/test_guide_figures.mjs`, `web/test_climate.mjs`, and accessibility audits run against regenerated `site/`
- **THEN** every gate exits 0 with exact agreement between `report.html`, raw trial medians, and candidate compiler digest
