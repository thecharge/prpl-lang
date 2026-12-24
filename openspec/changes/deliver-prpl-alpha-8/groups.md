# Explicit device groups

The [group coordinator](../../../crates/prpl-backend-gpu/src/group.rs) is a Rust backend API.
The [host adapter](../../../crates/prpl-backend-gpu/src/group/host.rs) executes scoped CPU threads.
The [walkthrough](../../../docs/guides/gpu-and-embedded.md#split-seven-elements-between-two-workers)
names two logical workers. This does not enable multi-GPU dispatch through `gpu.run`.
The driver fixtures supply synthetic identities, capabilities, byte buffers and failures.
No hardware driver, peer permission or throughput result is claimed.

## Selection, memory and recovery

Eight [driver tests](../../../crates/prpl-backend-gpu/tests/group_failures.rs) passed on Linux x86-64.
The group resolves every selector against the current visibility list before opening any slot.
IDs 80 and 20 swapped order. Explicit identity 80 followed the same participant.
A missing ordinal, duplicate identity, duplicate alias, unsupported operation and unsupported precision each opened zero slots.
Each selected participant reserves one window. The byte limit includes input, output, scratch and host staging.
With eight input bytes, four output bytes and eight scratch bytes per unit, 31 total bytes or eleven staging bytes failed.
A second refusal released the first slot. Recovery released both new slots.

A completion failure after another participant finished left all seven caller values unchanged.
The next explicit attempt succeeded. Cancellation with two pending operations released both exactly once.
Automatic placement retried the pure job on the simulated CPU after discarding all private results.
The same failure with external effects permitted no replay.
A driver must guarantee synchronized completion and retire any pending operations before returning storage.

## Grouped arithmetic

Five [threaded tests](../../../crates/prpl-backend-c11/tests/device_groups.rs) passed.
The example rejected ordinal two and preserved both output guards in the corresponding test.
The corrected selection owned ranges [0,4) and [4,7). Readback consumed the second range first.
Only after both reads did the coordinator publish all 28 bytes. The square roots were one through seven.
With 24 staging bytes per worker, the same answers took two rounds. Eleven bytes failed before submission.
The transcript check rejected an altered byte count and accepted the restored walkthrough.

Eleven matrix rows required three rounds per worker with two-row windows. Each row matched the scalar product.
Five independent four-point FFTs returned in reverse partition order and matched analytic spectra in input order.
Seven cancellation-sensitive reduction leaves merged to 12 with one, two, three, seven and nine requested workers.
The final two settings both used seven workers. The sums matched the scalar tree bit for bit.
Short results, worker panic and cancellation left the caller's prior output intact.

## Transfers

Three [transfer tests](../../../crates/prpl-backend-gpu/tests/transfer.rs) passed.
A denied direction copied ten bytes through a three-byte host window with a one-byte tail.
The reverse direction used a direct copy. Mixed providers skipped the peer probe in both directions.
A short read, short upload, short direct copy and cancellation discarded the destination before retry.
These results cover 37.1–10, 37.13, 37.16–19 and 37.27 at the coordinator and software level.
37.11–12, 37.14–15 and 37.20–26 require actual drivers or devices.

## Local reproduction

```sh
cargo test --locked -p prpl-backend-gpu
cargo test --locked -p prpl-backend-c11 --test device_groups
cargo test --locked -p prpl-stdlib
cargo run --quiet --locked -p prpl-backend-gpu --example group
```

The local delivery script checks the exact trace against the guide and runs the three test targets.
Rebuild the release pair before qualifying this source. Prior package receipts predate the scheduler and shared reduction changes.
