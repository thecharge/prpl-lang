# Specification: Language Learning And Reference

## Purpose

Define the language learning and reference requirements for PRPL.

## Requirements

### Requirement: First program and README
The generated README and quickstart SHALL teach one complete task from a clean directory.
They SHALL identify prerequisites, a browser path, supported installation targets and the expected output.

#### Scenario: Start with no PRPL knowledge
- **WHEN** a reader follows either path from the opening screen
- **THEN** they can run the program, explain the output, edit one input and run its test
- **AND** the local path also builds and launches a standalone executable without repository-only files

#### Scenario: Recover from a first error
- **WHEN** the reader uses a legacy string delimiter
- **THEN** the guide explains the highlighted location and shows the backtick correction
- **AND** the corrected program and its test produce the published results

### Requirement: Clear site boundaries
The portal SHALL separate Start, Learn, Reference, Guides, Examples and Performance.
It SHALL give Web a visible starting point and keep design-system experiments in a labeled lab.

#### Scenario: Find and return
- **WHEN** a first-time reader follows a deep link to a guide or searches for a symbol
- **THEN** the page shows its current section, breadcrumbs and a route to the relevant lesson or reference
- **AND** previous and next links stay within that section on desktop and mobile

#### Scenario: Build for the web
- **WHEN** a reader opens Web from Guides or Examples
- **THEN** they can follow one project through a request, validation, handler, response and rendered browser result
- **AND** the guide distinguishes browser WASM capabilities from server responsibilities and shows an invalid request and recovery

#### Scenario: Remove the comparison article
- **WHEN** a reader uses navigation, search, README, example cards or the embedded IDE
- **THEN** “Choosing PRPL for a data tool” and its promotional links are absent
- **AND** the old public URL leads to a useful guide and remains outside search and ordinary navigation

#### Scenario: Keep the working homepage
- **WHEN** a visitor opens the homepage
- **THEN** Web, Math and Lazy tabs expose runnable code, relevant guides and the correct IDE project
- **AND** the five existing demos remain immediately below the hero in their existing order

### Requirement: Readable and trustworthy language reference
The reference SHALL expose a searchable construct index, stable anchors and complete syntax, type and operator entries.
Every runnable example SHALL preserve formatting, dependencies and observed behavior.

#### Scenario: Keep operator tables intact
- **WHEN** the generator renders escaped bars, code spans, nested backticks, unions, logical OR or pipeline code
- **THEN** every row has its header count and each copied expression contains the correct literal tokens
- **AND** the three broken baseline rows render with four, four and three cells respectively

#### Scenario: Reject damaged tables
- **WHEN** a fixture loses a delimiter or introduces an extra unescaped separator
- **THEN** generation identifies the source row before publishing malformed output
- **AND** repairing that row restores the expected HTML and embedded help

#### Scenario: Read at narrow widths
- **WHEN** a reader uses 320, 390 or 1440 pixels at 100 or 200 percent zoom
- **THEN** headers remain associated, every column is reachable by keyboard and the document has no horizontal overflow
- **AND** code supports copy, wrapping or local scrolling without clipping, missing indentation or damaged text

#### Scenario: Understand an operation
- **WHEN** a reader looks up a type, alias, Boolean or bitwise operator, fallback or standard library call
- **THEN** the entry gives operand types, grouping, prerequisites, result, failure, repair and a complete formatted program
- **AND** the IDE opens the exact source, level, imports and data needed for the action
- **AND** tests use Test, executable programs use Run and non-executable fragments carry an explicit label

### Requirement: List slices and spreads from input to output
The guide SHALL teach selection, copying and replacement through a small end-to-end program.

#### Scenario: Repair one reading
- **WHEN** the reader follows the readings example in evidence.md
- **THEN** the program replaces 90 with 30 and prints both reports
- **AND** every intermediate slice shows indices, contents and the effect of excluding or including the endpoint

#### Scenario: Explore boundaries
- **WHEN** the reader tries an empty list, omitted endpoints, a negative index, reverse steps and an invalid bound
- **THEN** the lesson shows checked results or actual diagnostics, then a corrected run
- **AND** list expansion, record precedence, nested destructuring and optional fields each have a separate worked example
