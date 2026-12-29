---
name: prpl-distributed-cluster
description: Run @stage distributed pipelines, @checkpoint resume, fault injection, and rootless scratch OCI containers.
---

# PRPL Distributed Stages and Rootless OCI

Scale PRPL functions across cluster nodes with `@stage` and persist crash-safe state with `@checkpoint`.
Declare `stage = true` under `[capabilities]` in `pkg.toml` for Level 3 distributed builds.

## Distributed Workflow and Fault Recovery

- **`@stage(\`name\`)`**: marks an RPC stage boundary; serve workers with `--serve-stage <name> --listen host:port`.
- **`@checkpoint` + `prpl resume <checkpoint.json>`**: saves SHA-256 authenticated checkpoints and resumes after faults.
- **Fault injection**: test crash recovery deterministically with `--fail-stage <name>`.
- **Rootless OCI + Landlock**: package static `FROM scratch` images with `prpl build --container app.prpl -o app.oci`; Landlock LSM enforces `[capabilities]`.

```prpl
@stage(`scan`)
fn count_hits(lines: text[]): int {
    let matched = for line in lines {
        if line.contains(`ERR`) {
            yield 1
        }
    }
    return matched.len
}

@checkpoint
fn run_batch(seed: int): int {
    let hits = count_hits([`OK`, `ERR disk`, `ERR net`]) or 0
    return seed + hits
}

assert(run_batch(10) == 12, `stage and checkpoint`)
```

## Rules

- ALWAYS keep secrets in `[auth.<name>]` env vars (`E035`), never in `pkg.toml`.
- NEVER disable capability confinement or skip `prpl sec --json` before container packaging.
