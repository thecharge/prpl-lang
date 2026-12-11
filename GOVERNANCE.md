# PRPL Project Governance

PRPL stays simple, fast, and strictly MIT-licensed.

## 1. Core Principles

1. Intuition follows form, and form follows function.
2. Keep one clear form for each language concept.
3. Preserve zero-GC deterministic behavior across every target.
4. Never accept copyleft dependencies in the compiler, runtime, or standard library.

## 2. Decision Process

1. Contributors propose ideas through structured GitHub issues.
2. Maintainers review proposals against `SPEC.md` and `REQUIREMENTS.md`.
3. Every approved design becomes a validated OpenSpec change before code lands.
4. Maintainers merge changes only after all local hooks and verification gates pass.

## 3. Releases and Publishing

1. Maintainers cut releases only from approved `[release]` branches.
2. `prpl version --auto` computes every SemVer bump from the semantic API diff.
3. GitHub Pages updates only from passing E2E doc and WASM web IDE builds.
