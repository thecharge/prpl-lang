# PRPL project instructions

Apply the [PRPL standards skill](.agents/skills/prpl-standards/SKILL.md) before changing implementation, tooling, or release code.
Apply the [PRPL release actions skill](.agents/skills/prpl-release-actions/SKILL.md) for every release push. Enable Actions before push, wait for green runs, then disable Actions.
Follow the [coding guide](docs/guidelines/CODING_GUIDELINES.md) and [local workflow](docs/dev/WORKFLOW.md).
Keep quality gates active after archiving OpenSpec changes.

Use the existing checkout on local main. Only create a linked Git worktree with explicit user permission for that worktree.
A release request alone does not grant that permission.
