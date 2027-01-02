# PRPL `v1.0.0-alpha.8.9` One-Time Mutation Waiver

The project owner grants a one-time waiver for `MUT-001` and `PERF-005` on `v1.0.0-alpha.8.9` only.

## Scope

This waiver covers only the `v1.0.0-alpha.8.9` release tag.
It does not weaken `policies/mutation-assurance.toml` or alter any locked policy rule.
`prpl graph policy check --json` still reports `MUT-001` and `PERF-005` as active halts.
Zero other policy halts remain across all 152 rules.

## Sunset Clause

`v1.0.0-alpha.8.9` is the final release that permits any mutation waiver.
This waiver expires automatically in `v1.0.0-alpha.9.0`.
Section 4 of `openspec/changes/deliver-prpl-alpha-9-0/tasks.md` tracks full closure for `v1.0.0-alpha.9.0`.
Future releases must achieve 100% fresh per-crate mutation coverage at or above 80% with zero waivers.

## Raw 30-Crate Evidence

Both the hypergraph `v_mutants` view and `scripts/mutation_ledger.py` appear below without omitted rows.

- Hypergraph `v_mutants` summary: 21 of 30 crates pass (`ok`, `is_fresh=1`, `kill_pct >= 80`); 9 crates remain deferred.
- `mutation_ledger.py` summary: 30 total crates, 26 with mutastic JSON reports, 4 missing, 3 zero-mutant, 15 pass, 15 fail.
- `mutation_ledger.py` totals: `killed=9012`, `survived=1598`, `uncovered=1499`, `timeout=118`, `ignored=263`, `invalid=0`.

| Crate | `v_mutants` Status | `v_mutants` Fresh | `v_mutants` Kill% | Ledger Kill% | Ledger Kill | Ledger Surv | Ledger NoCov | Ledger T/O | Ledger Ign | Ledger Gate |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `prpl-backend` | `ok` | `1` | 86% | 82.68% | 148 | 6 | 23 | 2 | 0 | PASS |
| `prpl-backend-c11` | `error` | `0` | 81% | N/A | 0 | 0 | 0 | 0 | 0 | FAIL |
| `prpl-backend-cranelift` | `ok` | `1` | 81% | 82.35% | 625 | 123 | 9 | 2 | 0 | PASS |
| `prpl-backend-gpu` | `ok` | `1` | 90% | 87.54% | 295 | 32 | 10 | 0 | 0 | PASS |
| `prpl-backend-hdl` | `ok` | `1` | 69% | 85.88% | 523 | 33 | 51 | 2 | 14 | PASS |
| `prpl-backend-llvm` | `ok` | `1` | 81% | 90.44% | 454 | 38 | 10 | 0 | 3 | PASS |
| `prpl-backend-smt` | `ok` | `1` | 83% | 88.52% | 54 | 7 | 0 | 0 | 1 | PASS |
| `prpl-backend-wasm-lite` | `ok` | `1` | 100% | 100.00% | 9 | 0 | 0 | 0 | 0 | PASS |
| `prpl-check` | `ok` | `1` | 80% | 89.35% | 646 | 50 | 27 | 0 | 20 | PASS |
| `prpl-cli` | `error` | `0` | 73% | 57.71% | 1052 | 266 | 436 | 69 | 158 | FAIL |
| `prpl-config` | `ok` | `1` | 85% | 80.69% | 188 | 33 | 9 | 3 | 0 | PASS |
| `prpl-constants` | `ok` | `1` | 90% | 81.82% | 9 | 1 | 1 | 0 | 0 | PASS |
| `prpl-diag` | `ok` | `1` | 100% | 100.00% | 7 | 0 | 0 | 0 | 0 | PASS |
| `prpl-expand` | `ok` | `1` | 100% | 100.00% | 68 | 0 | 0 | 0 | 2 | PASS |
| `prpl-interop` | `ok` | `1` | 100% | N/A | 0 | 0 | 0 | 0 | 0 | FAIL |
| `prpl-lsp` | `ok` | `1` | 81% | 76.44% | 464 | 104 | 39 | 0 | 5 | FAIL |
| `prpl-mcp` | `error` | `0` | 65% | 76.26% | 106 | 25 | 6 | 2 | 0 | FAIL |
| `prpl-opt` | `ok` | `1` | 74% | 71.11% | 1686 | 365 | 317 | 3 | 19 | FAIL |
| `prpl-pir` | `ok` | `1` | 81% | 87.96% | 285 | 35 | 3 | 1 | 4 | PASS |
| `prpl-pkg` | `error` | `0` | 64% | 63.58% | 391 | 152 | 72 | 0 | 1 | FAIL |
| `prpl-query` | `stale` | `0` | 0% | N/A | 0 | 0 | 0 | 0 | 0 | FAIL |
| `prpl-spell` | `ok` | `1` | 100% | N/A | 0 | 0 | 0 | 0 | 0 | FAIL |
| `prpl-stdlib` | `stale` | `0` | 0% | N/A | 0 | 0 | 0 | 0 | 0 | FAIL |
| `prpl-stdlib-meta` | `ok` | `1` | 87% | 38.30% | 36 | 1 | 57 | 0 | 0 | FAIL |
| `prpl-syntax` | `ok` | `1` | 91% | 82.76% | 96 | 8 | 12 | 0 | 0 | PASS |
| `prpl-test` | `stale` | `0` | 0% | N/A | 0 | 0 | 0 | 0 | 0 | FAIL |
| `prpl-test-support` | `ok` | `1` | 93% | 12.82% | 15 | 1 | 100 | 1 | 4 | FAIL |
| `prpl-types` | `ok` | `1` | 100% | N/A | 0 | 0 | 0 | 0 | 0 | FAIL |
| `prpl-vm` | `ok` | `1` | 85% | 73.21% | 1823 | 317 | 317 | 33 | 25 | FAIL |
| `prpl-wasm-web` | `ok` | `1` | 96% | 96.97% | 32 | 1 | 0 | 0 | 7 | PASS |

## Deferred Crates in `v_mutants` (9)

Nine crates need fresh mutation runs or higher kill rates in `v1.0.0-alpha.9.0`:

- `prpl-backend-c11` (`error`, stale, 81% in `v_mutants`; missing mutastic JSON report)
- `prpl-backend-hdl` (`ok`, fresh, 69% in `v_mutants`)
- `prpl-cli` (`error`, stale, 73% in `v_mutants`; 57.71% in mutastic JSON)
- `prpl-mcp` (`error`, stale, 65% in `v_mutants`; 76.26% in mutastic JSON)
- `prpl-opt` (`ok`, fresh, 74% in `v_mutants`; 71.11% in mutastic JSON)
- `prpl-pkg` (`error`, stale, 64% in `v_mutants`; 63.58% in mutastic JSON)
- `prpl-query` (`stale`, 0% in `v_mutants`; missing mutastic JSON report)
- `prpl-stdlib` (`stale`, 0% in `v_mutants`; missing mutastic JSON report)
- `prpl-test` (`stale`, 0% in `v_mutants`; missing mutastic JSON report)
