# Distributed `@stage` and Checkpoints Guide

Level 3 PRPL lets you split pipelines across processes or containers with `@stage("name")`.
The runtime handles transport selection, failure reporting, trace propagation, and checkpoint recovery.

## Writing a Distributed Stage

Mark stage functions with `@stage("worker")` and handle remote failures explicitly with `or`.
Every stage call returns a typed `NodeError` on crash, timeout, or network partition.

```prpl
@stage("worker")
@checkpoint
fn process_chunk(id: int, weight: int): int {
    return id * weight
}

let out = process_chunk(7, 6) or exit "worker unavailable"
print("stage_result={out}")
```

## Transport Negotiation Order

The C11 cluster runtime picks the fastest available transport automatically:

1. **POSIX Shared Memory (SHM)** for co-located processes on the same host.
2. **GPU IPC / NVLink** for pinned GPU tensor handoffs.
3. **RDMA / SoftRoCE (`rxe`)** for low-latency cluster interconnects.
4. **QUIC / TCP** for cross-container and wide-area links.

## Checkpoints and `prpl resume`

Functions marked with `@checkpoint` persist closed-value state with a SHA-256 integrity digest.
Resume any saved checkpoint from the command line:

```bash
prpl resume ./state.ckpt.json
```

If a checkpoint file is modified or truncated, `prpl resume` rejects it immediately before executing any code.
See [examples/14_distributed_stage_checkpoint.prpl](../../examples/14_distributed_stage_checkpoint.prpl) for a complete runnable example.
