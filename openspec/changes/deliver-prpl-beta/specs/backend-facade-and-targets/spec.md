## ADDED Requirements

### Requirement: Conditional C11 static linking for TLS and SQLite without bloating pure binaries
The C11 backend (`prpl-backend-c11`) SHALL compile and link the vendored SQLite amalgamation or static TLS library ONLY when the PIR module imports `std/db` or `std/http`, guaranteeing zero binary size increase for pure CLI and embedded builds such as `prpl-grep`, `prpl-jq`, and MCU firmware.

#### Scenario: Pure CLI binary keeps zero SQLite or TLS symbols
- **WHEN** `prpl build examples/prpl_grep/main.prpl` compiles a program that does not import `std/db` or `std/http`
- **THEN** the resulting static musl binary contains zero `sqlite3_` or TLS library symbols and stays under 300 KiB stripped.

### Requirement: C11 `#line` source-map emission for DWARF debugging
When `BuildOptions.debug_info` is enabled (`prpl build -g`), the C11 backend SHALL emit `#line <prpl_line> "<prpl_file>"` directives before lowered statements and function bodies so DWARF debuggers map machine PCs directly back to `.prpl` source lines.

#### Scenario: Emitted C11 with `-g` maps back to `.prpl` source file
- **WHEN** `prpl build -g --emit-c app.prpl` runs
- **THEN** the generated C11 source contains valid `#line` directives pointing to `app.prpl` and compiles cleanly with `-g -O0`.
