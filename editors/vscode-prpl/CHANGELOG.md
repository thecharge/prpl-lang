# Changelog

All notable changes to the PRPL VS Code extension appear in this file.

## [1.0.0-alpha.8.9] - 2026-12-31

### Added

- Added a 128x128 extension icon (`icon.png`) for Marketplace and Open VSX packaging.
- Added nested brace handling inside backtick string interpolations (`{expr}`).
- Added explicit `punctuation.definition.string.begin.prpl` and `end.prpl` captures.

### Fixed

- Kept all TextMate regexes PCRE-clean across VS Code and Open VSX.

## [1.0.0-alpha.8.8] - 2026-12-28

### Added

- Added `prpl lsp` language server integration and `prpl dap` debug adapter support.
- Added progressive verification level setting (`prpl.level` for Levels 1, 2, and 3).
