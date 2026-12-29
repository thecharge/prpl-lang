# Follow the memory used by a PRPL program

An order processor needs space to read each line, validate the order and update a running total.
You want to keep the total when the file closes. You can release the temporary records.

## Follow two orders across a scope

Open the [JSONL example](../../examples/site_showcase/lazy_jsonl_data/lazy_jsonl_data.prpl) beside its [five input lines](../../examples/site_showcase/lazy_jsonl_data/orders.jsonl).
Run these commands from the repository root with the alpha.8 development compiler.

```sh
cd examples/site_showcase/lazy_jsonl_data
prpl run --vm lazy_jsonl_data.prpl
prpl run --mem-engine tree lazy_jsonl_data.prpl
prpl run --mem-engine slab lazy_jsonl_data.prpl
```

All three runs print the same summary.

```text
Accepted 2, skipped 3, total 100.50
```

A **scope** is the part of a program where a value lives.
The block inside `summarize_jsonl` gives the work a 4 MiB budget.
A **budget** limits how much managed storage the work can use at once.

| Step | What the program keeps | What can go away |
| --- | --- | --- |
| Read order 1 | The Decimal total becomes `25.00`. | The line and parsed fields |
| Skip two rows | The total stays at `25.00`. | Invalid JSON and the negative amount |
| Read order 3 | Adding `75.50` gives `100.50`. | The third order's fields |
| Reject the empty ID | Two accepted rows and three rejected rows | The last input line |
| Return the summary | The caller owns the counts and Decimal total. | Temporary storage from the block |
| Parse another order | The new amount is `2.25`. The original total remains `100.50`. | The new record after its assertion |

Returning a value transfers responsibility for its lifetime to the caller.
The runtime can keep or copy the storage that the result needs.
The extra order exercises the original summary after another allocation.
A missing file stops the program before it prints a summary.

## Lower the budget and retry

Start in a fresh directory. Save this file as `main.prpl`.
The two calls ask for the same 500 numbers.

```prpl
use `std/mem`

fn count(n: int): int {
    let ids = for i in 0..n {
        yield i
    }
    return len(ids)
}

let first = mem.limit(1024, () => count(500)) or -1
let retry = mem.limit(8192, () => count(500)) or -1
print(first, retry)
```

Use a Level 2 package. Save the following settings in `pkg.toml`.

```toml
[package]
name = "orders"
version = "1.0.0"
level = 2
license = "MIT"

[memory]
preferred = "tree"
supported = ["tree", "slab"]
zero_storage_safe = true
spill_policy = "forbid"
```

Save the deployment settings in `cluster.toml`. This run selects the slab backend and disables disk spill.

```toml
[memory]
backend = "slab"
budget = "64MB"
spill = "none"
```

```sh
prpl run --vm main.prpl
prpl run main.prpl
prpl profile --slots main.prpl
prpl profile --json main.prpl
```

Both runs print `-1 500`.
The first request exceeds 1,024 bytes. The block returns a memory error and `or -1` supplies the fallback.
The retry has 8,192 bytes available. It returns the length and releases the list.

### Read the profile

The VM accounts for a 16-byte header and eight bytes per integer here.
The list needs 4,016 bytes. One VM accounting unit covers 16 bytes.
The first request fails before it occupies any units.

| Observation | Bytes or units | How to check it |
| --- | ---: | --- |
| First block limit | 1,024 bytes | First argument to `mem.limit` |
| Second block limit | 8,192 bytes | Retry argument |
| Peak live storage | 4,016 bytes | `vm_peak_bytes` |
| Allocations charged to orders | 4,016 bytes | `package_bytes.orders` |
| Units acquired and released | 251 each | `slots.acquired` and `slots.released` |
| Units still occupied | 0 | `slots.live` |

Process memory includes the interpreter, code, stacks and operating system buffers.
On Linux, `os_rss_peak_bytes` gives the highest resident memory observed for the process.
One local run reached 43,851,776 bytes. Expect that number to change on your machine.
VM units describe logical storage. Physical allocator sizes and alignment can differ.

Use `--slots --json` to distinguish a budget charge from storage capacity.
On the VM, `collection_capacity_bytes` counts usable space in retained lists, records,
texts and set indexes. It measures top-level bindings when the program finishes.
It includes spare slots. A shared row counts for each reference. Hash control
bytes and allocator metadata are outside that count.
With `--native`, multiply `slots.peak` by 16 for peak reserved arena bytes.
The field `thread_peak_charged_bytes` reports the highest live budget charge
seen by any one thread. Use the process peak for the overall resident footprint.

## Choose a storage policy

The package lists its supported backends in `pkg.toml`. Deployment settings in `cluster.toml` select one.
Change `backend` to `"tree"` and run the profile again.
The backend label changes. The example still reports a peak of 4,016 bytes and zero live units at exit.

| Choice | What it controls | Limit to check |
| --- | --- | --- |
| Tree | Native code groups allocations in pages and can reuse pages after a scope ends. | A reset can keep spare pages. |
| Slab | Native code advances an offset in a contiguous buffer and rewinds it on exit. | A contiguous buffer can fill up. |
| Fixed slab | The native entry reserves a buffer with a configured ceiling. | Add `"fixed_slab"` to the supported list before selecting it. |
| Auto | This compiler selects tree for the entry. | The supported list must include `"auto"`. |
| Heap | The native build option `--mem-engine heap` requests individual allocations. | Heap is a compiler option outside the cluster backend list. |

An unsupported choice or forbidden disk spill gives `E049`. A malformed cluster setting gives `E045`.
Try `spill = "disk"` with this package, then restore `"none"` and rerun the example.
The compiler checks whether disk spill is allowed. The profile does not establish that any page reached disk.

## Keep recent readings and remember the first one

A **Ring** holds a fixed number of recent values. A **Board** associates keys with values.
Imagine a display that shows the latest two readings and keeps the first reading for comparison.
The [recordings below](#replay) use 10, 20 and 30. The Board stores 10 under the key `first`.

Run the example from the repository root. Change `tree` to `slab`, `fixed_slab` or `heap` to compare native allocation policies.

```sh
prpl run --level 2 --mem-engine tree benchmarks/workers/recent.prpl
prpl profile --level 2 --native --slots --json --mem-engine tree benchmarks/workers/recent.prpl
```

The third push returns 10 because the Ring needs that position for 30.
Reading the Ring now gives `[20, 30]`. Popping its oldest reading returns 20.
The Board still returns 10. Deleting `first` succeeds and leaves zero entries.

Change `queue.ring(2)` to `queue.ring(3)`. Now all three readings fit.
The third push returns `null` and the next pop returns 10.

| Ring capacity | Readings before pop | Peak native units | Released at exit | Units left |
| ---: | --- | ---: | ---: | ---: |
| 2 | `[20, 30]` | 87 | 87 | 0 |
| 3 | `[10, 20, 30]` | 92 | 92 | 0 |

These Linux measurements matched across all four policies. The count includes temporary lists and printed output.
One native arena unit occupies 16 bytes. The counter tracks aligned reservations, including padding.
It excludes unused page capacity, external buffers and allocator metadata. A Ring position can hold a value spanning several units.
The process can keep pages after the live count falls.

### Choose where a dependency allocates

Use `[memory.packages]` in `cluster.toml` to override a dependency by name.
For example, set `geo = "tree"` there and `backend = "slab"` under `[memory]`.
In a mixed native build, `package_backends` identifies the packages that reserved arena space.
Read `package_arena_bytes` for cumulative reservations. Returning a list keeps it readable after the dependency returns.
Both packages still share the application budget.

### What happens when memory fills up?

The Ring replaces an entry even when plenty of RAM remains. A Board keeps its keys until you remove them.
Neither saves data across restarts. A fixed slab can refuse a request when its remaining contiguous space runs out.

**Disk spill** moves inactive data to temporary storage so another value can use RAM.
The generated program above has no automatic disk eviction. Choosing `slab` alone cannot make a rejected allocation fit.
The separate C runtime demonstrates spill under pressure. Run the following check from the repository root on Linux.

```sh
gcc -std=c11 -O2 -I runtime/c11 runtime/c11/prpl_owner.c runtime/c11/prpl_tree.c \
    runtime/c11/prpl_slab.c runtime/c11/test_pressure.c -lm -pthread -o target/pressure
target/pressure
```

The check pins 16 bytes in a 272-byte budget. Only one of two 256-byte values fits beside the pin.
Each read brings back the requested value and moves its paused neighbor to a private file.
The check verifies 100,000 reads and 100,001 spills. It also checks that a forbidden or pinned region stays resident.
The timing fields vary between runs. Spill files serve the running process and provide no recovery after a restart.

See the [memory package](../../examples/06_memory_backends/main.prpl) for another bounded computation.
