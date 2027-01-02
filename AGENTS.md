# PRPL project instructions

Apply the [PRPL standards skill](.agents/skills/prpl-standards/SKILL.md) before changing implementation, tooling, or release code.
Apply the [agent orchestration skill](.agents/skills/prpl-agent-orchestration/SKILL.md) when spawning workers or running shift-left hypergraph caching.
Apply the [proof-first engineering skill](.agents/skills/prpl-proof-first-engineering/SKILL.md) before designing new algorithms, passes, or formal claims.
Apply the [SQLite hypergraph skill](.agents/skills/prpl-sqlite-hypergraph/SKILL.md) before changing `crates/prpl-query/` or SQLite queries.
Apply the [hypergraph optimization and security skill](.agents/skills/prpl-hypergraph-opt-and-security/SKILL.md) when auditing repositories for performance hotspots or skill security threats.
Apply the [security and compliance skill](.agents/skills/prpl-security-and-compliance/SKILL.md) before changing crypto, TLS, C11 runtimes, or packaging.
Apply the [docs and release hygiene skill](.agents/skills/prpl-docs-and-release-hygiene/SKILL.md) before changing docs, templates, or site assets.
Apply the [PRPL release actions skill](.agents/skills/prpl-release-actions/SKILL.md) and [release plan](docs/dev/RELEASE_PLAN.md) for releases. Get explicit user authorization for that release before enabling GitHub Actions or pushing a release tag. Wait for green runs, then disable Actions.
Follow the [coding guide](docs/guidelines/CODING_GUIDELINES.md) and [local workflow](docs/dev/WORKFLOW.md).
Keep quality gates active after archiving OpenSpec changes.
Enforce 1-agent-per-crate ownership and shift-left unit plus mutation caching (`>= 80%`) via `scripts/verify_agent_rlvr.py`.
Any reward hack or disobedience triggers `REJECT_AND_PENALIZE` and a full stop.

Use the existing checkout on local main. Only create a linked Git worktree with explicit user permission for that worktree.
A release request alone does not grant that permission.
