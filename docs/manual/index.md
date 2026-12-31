# PRPL Language Manual

This manual specifies the PRPL programming language.
It serves as the normative reference for syntax, semantics, memory safety, and compiler diagnostics.

## Manual Sections

- [Formal Grammar](grammar.md): Canonical GBNF grammar synced directly with `tests/grammar/prpl.gbnf`.
- [Static Semantics and Memory Model](semantics.md): Types, refinements, ownership, arena scopes, concurrency, and Language Levels 1 through 3.
- [Diagnostic Encyclopedia](diagnostics.md): Complete catalog of compile errors, warnings, and runtime faults from `prpl-diag`.

## Companion References

- [Language Compliance Matrix](../compliance/language-matrix.md): Feature, CLI, diagnostic, and standard library coverage across all eight backends.
- [Standard Library Decision Matrix](../guides/stdlib-decision-matrix.md): Module selection, capabilities, complexity, and target support for all 66 `std/*` modules.
- [Standard Library Reference](../guides/stdlib-reference.md): Executable API examples for built-ins and standard modules.
- [PRPL Language Book](../language/index.md): Sixteen progressive chapters with end-to-end verified examples.

## Normative Guarantees

PRPL enforces memory safety without a garbage collector.
The compiler checks types, refinements, capabilities, and error handling before execution.
Every runtime fault traps cleanly with a stable `F0xx` code.
All eight compiler backends share one semantic specification.
