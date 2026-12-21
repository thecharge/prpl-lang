# Distributed `@stage`, Multi-Core Scaling, and Checkpoints Guide

PRPL scales cleanly from one thread to multi-core CPUs to multi-machine clusters using the same code structure.

## 1. Same Machine: From 1 Thread to All CPU Cores (`cap`)

Use `for x in items cap N` to control local parallelism without locks or threads boilerplate:
- `cap 1`: runs sequentially on one thread (deterministic debugging).
- `cap 4`: runs up to 4 parallel workers on the local machine.
- `cap 0`: dynamically matches available CPU cores (or container cgroup CPU quota).

```prpl
fn square(n: int): int {
    return n * n
}

test `cap scales from 1 thread to 4 workers with identical order` {
    let inputs = [1, 2, 3, 4, 5, 6]
    let single = for x in inputs cap 1 { yield square(x) }
    let multi = for x in inputs cap 4 { yield square(x) }
    assert(single == multi, `cap output order is always deterministic`)
}
```

## 2. Across Machines: `` @stage(`name`) `` and `cluster.toml`

At Level 3, mark remote work functions with `` @stage(`worker`) ``.
Always handle remote failures (`NodeError`) with `or` so a dead worker never crashes your coordinator:

```prpl
@stage(`worker`)
@checkpoint
fn process_chunk(id: int, weight: int): int {
    return id * weight
}

let out = process_chunk(7, 6) or 0
print(`stage_result={out}`)
```

Connect machines by declaring stage endpoints in `cluster.toml`:

```toml
[stages.worker]
transport = "tcp"
endpoints = ["10.0.1.11:9100", "10.0.1.12:9100"]
timeout_ms = 5000
```

## 3. Transport Negotiation Order (`transport = "auto"`)

When `transport = "auto"` is configured, the C11 cluster runtime selects the fastest link automatically:

1. **POSIX Shared Memory (SHM)** for co-located processes on the same host.
2. **GPU IPC / NVLink** for pinned GPU tensor handoffs.
3. **RDMA / SoftRoCE (`rxe`)** for low-latency cluster interconnects.
4. **QUIC / TCP** for cross-container and multi-machine networks.

## 4. Crash Recovery: Checkpoints and `prpl resume`

Functions marked with `@checkpoint` save closed-value state with a SHA-256 integrity digest.
If a node crashes (`SIGKILL`) or loses network connectivity, resume from the last valid checkpoint:

```bash
prpl resume ./state.ckpt.json
```

If a checkpoint file is corrupted or truncated, `prpl resume` rejects it before running any code.
See [examples/14_distributed_stage_checkpoint.prpl](../../examples/14_distributed_stage_checkpoint.prpl) for a runnable example.
