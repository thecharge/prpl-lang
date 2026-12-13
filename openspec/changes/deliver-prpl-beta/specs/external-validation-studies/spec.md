## ADDED Requirements

### Requirement: Pinned 1B-model 50-task constrained-decoding benchmark (`B-PER-2`)
The repository SHALL include a reproducible 50-task benchmark harness (`benchmarks/llm_1b/`) running pinned small open models (`Qwen2.5-1.5B-Instruct` and `Llama-3.2-1B-Instruct`) using `llama.cpp` + `llguidance` constrained by `prpl.gbnf`, measuring compile-and-pass rate against `prpl check` and `prpl test` (target: `>= 80%` first-attempt pass rate).

#### Scenario: Automated 50-task benchmark produces verified JSON and Markdown report
- **WHEN** `benchmarks/llm_1b/run_benchmark.sh` runs all 50 tasks against `prpl.gbnf` constrained decoding
- **THEN** every generated solution is checked and executed by `prpl`, exact pass/fail counts and latency metrics are written to `benchmarks/llm_1b/results/report.json`, and the report is surfaced in the documentation portal.

### Requirement: 5-learner 15-minute and 2-hour usability study (`B-PER-1`)
The project SHALL run and publish a structured 5-learner usability study (`docs/guides/usability-study.md`) measuring time-to-first-working-program (target `<= 15 minutes`), time-to-app-completion (`<= 2 hours`), error-recovery success from PRPL diagnostics, and top syntax/tooling friction items fed directly into `v1.0.0` GA polish.

#### Scenario: Published usability report records real learner metrics and actionable fixes
- **WHEN** the 5-learner study completes
- **THEN** `docs/guides/usability-study.md` publishes anonymized task timings, diagnostic clarity scores, and tracked issue IDs for every friction point discovered.
