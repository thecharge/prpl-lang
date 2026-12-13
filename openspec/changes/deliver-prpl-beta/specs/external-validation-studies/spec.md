## ADDED Requirements

### Requirement: Real pinned 1B-model 50-task constrained-decoding benchmark (`B-PER-2`, `Gap 17`)
The repository SHALL include a reproducible 50-task benchmark harness (`benchmarks/llm_1b/`) running real pinned small open models (`Qwen2.5-1.5B-Instruct` and `Llama-3.2-1B-Instruct`) using `llama.cpp` + `llguidance` constrained by `prpl.gbnf`. Oracle reference execution remains a prerequisite only and SHALL NOT substitute for live model runs.

To prevent constant-output cheating across template families, every task SHALL be graded via both `prpl check` and independent `prpl test` suites including unseen inputs and multi-function application tasks. Both models SHALL be reported separately with frozen prompts, grammar, model hashes, decoding parameters, timeouts, latency, token counts, and failure classes, strictly separating first-attempt pass rates (`>= 40/50`, `>= 80%`) from any retries.

#### Scenario: Live pinned 1B-model runs produce separate verified reports (`B22a`)
- **WHEN** `benchmarks/llm_1b/run_benchmark.sh` runs both pinned models with fresh conversation state per task across all 50 tasks plus unseen test cases
- **THEN** every first-attempt output is saved before any repair, verified by `prpl check` and independent tests, and written with model digests and exact pass/fail/timeout totals to `benchmarks/llm_1b/results/report.json` (achieving `>= 40/50` first attempts per model).

### Requirement: 5-learner 15-minute and 2-hour usability study (`B-PER-1`, `Gap 17`)
After repairing the broken Chapter 5 CSV lesson (`Gap 07`) and mobile/IDE onboarding (`Gap 13`), the project SHALL run and publish a structured 5-learner usability study (`docs/guides/usability-study.md`) starting from a clean browser and clean host, measuring unaided time-to-first-working-program (`>= 4/5` learners `<= 15 minutes`), unaided time-to-app-completion (`>= 4/5` learners `<= 120 minutes`), error-recovery time on an injected error, diagnostic clarity scores, and all abandonments/interventions.

#### Scenario: Published usability report records five independent learner sessions (`B22b`)
- **WHEN** all five independent learner sessions complete and any resulting lesson fix is retested separately
- **THEN** `docs/guides/usability-study.md` publishes five anonymized session records with exact timings, interventions, diagnostic recovery times, clarity ratings, and tracked issue IDs for every friction point discovered.
