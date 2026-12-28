# PRPL Design Intent: Human–Agent Co-Design

PRPL is a typed systems language designed for humans and AI coding agents to author verified software together.
Every core language rule reduces syntax ambiguity for agents while keeping contracts readable for human review.

## 1. Division of Labor

Humans own the specification and trust boundary.
Agents author implementations, refactors, and test cases inside those boundaries.
The compiler, runtime, and vendored Z3 solver enforce every boundary mechanically.

| Responsibility | Primary Owner | Mechanical Enforcement |
|---|---|---|
| Data schemas and value ranges (`type ... check(...)`) | Human | Static type checker and runtime `as`/`or` boundary |
| Capabilities (`[capabilities]` in `pkg.toml`) | Human | Fail-closed capability checker (`E016`, `E018`) |
| Memory budgets (`mem.limit`) | Human | Deterministic tree/slab arenas and `MemoryError.Full` |
| Formal invariants (`prove`) | Human | Statically linked vendored Z3 SMT solver |
| Structural limits (`[compliance]` in `pkg.toml`) | Human | Compiler complexity and nesting gate (`E017`) |
| Implementation and tests | AI Agent | `prpl check --json`, `prpl fix`, `prpl test`, `prpl sec` |

## 2. Why PRPL Is Built for Agent Authorship

### Canonical Grammar for Constrained Decoding

PRPL uses 27 keywords, one loop keyword (`for`), and unified backtick strings.
The canonical grammar lives in [prpl.gbnf](https://prpl.sndv.xyz/prpl.gbnf) (`tests/grammar/prpl.gbnf`).
`prpl fmt` emits one canonical form that matches `prpl.gbnf` byte for byte.
Agents can generate syntactically valid programs directly with `llama.cpp` or `llguidance` constrained decoding.

### Compact Context Surface

Large codebases overflow agent context windows.
`prpl sig` emits a complete package API and memory signature in under 2,000 tokens.
`docs/llms.txt` provides a single-file language reference generated from passing tests.
`docs/kb.json` embeds into `prpl lsp` at compile time so hover documentation works offline.

### Closed-Loop Self-Healing Tooling

Every compiler command supports machine-readable feedback so agents can repair errors without guesswork.

1. Run `prpl sig` to read package types, signatures, and memory budgets.
2. Author or edit code using `prpl.gbnf` and [the agent authoring skill](skills/prpl-agent-authoring/SKILL.md).
3. Run `prpl check --json` to get structured diagnostics with file, line, and code.
4. Run `prpl fix` to apply mechanical patches and `prpl fmt` to canonicalize formatting.
5. Run `prpl test --json` to verify `@unit`, `@integration`, and `@e2e` cases on both VM and C11 engines.
6. Run `prpl prove`, `prpl sec --json`, and `prpl mutate` to verify proofs, taint rules, and test strength.
7. Run `prpl graph gates` and `prpl graph triage --json` to check repository-wide invariants before release.

### Deterministic Execution and Bounded Resources

PRPL avoids hidden allocator churn, implicit numeric casts, and function-colour async splits.
Errors propagate explicitly through `or` and typed `Fault` values.
Bounded `for ... cap N` loops and M:N async reactors keep concurrency safe by construction.
The same source runs on the Tier-0 VM, native C11, LLVM, WebAssembly, GPU, and embedded MCUs.

## 3. References

- Canonical GBNF grammar: [prpl.gbnf](https://prpl.sndv.xyz/prpl.gbnf) (`tests/grammar/prpl.gbnf`)
- Constrained decoding harness: [run_benchmark.py](https://github.com/thecharge/prpl-lang/blob/main/benchmarks/constrained_decoding/run_benchmark.py)
- LLM quick reference: [llms.txt](llms.txt)
- Agent authoring skill: [prpl-agent-authoring/SKILL.md](skills/prpl-agent-authoring/SKILL.md)
- Starter skill: [prpl-programming/SKILL.md](skills/prpl-programming/SKILL.md)
